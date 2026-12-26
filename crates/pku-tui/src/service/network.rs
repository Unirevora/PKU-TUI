//! A TUN can accept TCP immediately and then stall during TLS. Choose a
//! working address before handing any request (including a POST) to cyper.
use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use crate::campus::api::{Client, ClientBuilder};
use compio::net::{TcpSocket, TcpStream, ToSocketAddrsAsync};
use compio::time::{sleep, timeout};
use compio::tls::{TlsConnector, TlsStream};
use cyper::resolve::Resolve;
use futures_util::{FutureExt, Stream, future, stream};
use http::Uri;

pub(super) fn client_builder() -> anyhow::Result<ClientBuilder> {
    let builder = Client::builder();
    if std::env::var("PKU_TUI_NETWORK").as_deref() == Ok("system") {
        return Ok(builder);
    }
    builder.campus_resolver(CampusResolver::default())
}

#[derive(Default)]
struct CampusResolver {
    // At most one entry per known service. Never persist addresses or interface choices.
    prefer_alternate: RefCell<HashSet<IpAddr>>,
}

// Alternate campus A records verified with the original hostnames. These
// are only candidates for TLS on port 443, never replacements for the URL.
fn campus_address(host: &str) -> Option<IpAddr> {
    let octets = match host {
        "iaaa.pku.edu.cn" => [162, 105, 131, 147],
        "portal.pku.edu.cn" => [162, 105, 120, 171],
        "course.pku.edu.cn" => [162, 105, 205, 204],
        "elective.pku.edu.cn" => [162, 105, 131, 132],
        _ => return None,
    };
    Some(Ipv4Addr::from(octets).into())
}

// Only use a physical adapter for the alternate connection. The primary
// always uses the OS route. Re-read adapters after network changes.
#[cfg(windows)]
fn campus_source() -> Option<IpAddr> {
    use ipconfig::{IfType, OperStatus};
    let adapters = ipconfig::get_adapters().ok()?;
    let active = |a: &ipconfig::Adapter| a.oper_status() == OperStatus::IfOperStatusUp;
    fn tun_address(ip: &IpAddr) -> bool {
        matches!(ip, IpAddr::V4(ip) if matches!(ip.octets(), [198, 18 | 19, _, _]))
    }
    let tun = adapters
        .iter()
        .any(|a| active(a) && a.ip_addresses().iter().any(tun_address));
    adapters.iter()
        .filter(|a| active(a) && matches!(a.if_type(), IfType::EthernetCsmacd | IfType::Ieee80211))
        .filter(|a| a.gateways().iter().any(IpAddr::is_ipv4))
        .filter_map(|a| {
            let campus = a.dns_servers().iter().any(|ip|
                matches!(ip, IpAddr::V4(ip) if matches!(ip.octets(), [162,105,_,_]))
            );
            let source = a.ip_addresses().iter().copied().find(|ip| {
                matches!(ip, IpAddr::V4(v4) if !v4.is_link_local() && !v4.is_loopback() && !v4.is_unspecified())
                    && !tun_address(ip)
            })?;
            (campus || tun).then_some((!campus, a.ipv4_metric(), source))
        })
        .min().map(|(_, _, source)| source)
}

#[cfg(not(windows))]
fn campus_source() -> Option<IpAddr> {
    None
}

async fn alternate_stream(ip: IpAddr) -> io::Result<TcpStream> {
    let remote = SocketAddr::new(ip, 443);
    let source = compio::runtime::spawn_blocking(campus_source)
        .await
        .ok()
        .flatten();
    if let Some(local) = source {
        let socket = TcpSocket::new_v4().await?;
        socket.bind(SocketAddr::new(local, 0)).await?;
        return socket.connect(remote).await;
    }
    TcpStream::connect(remote).await
}

impl Resolve for CampusResolver {
    type Err = io::Error;

    async fn resolve(&self, uri: &Uri) -> io::Result<impl Stream<Item = IpAddr> + '_> {
        let host = uri
            .host()
            .ok_or_else(|| io::Error::other("请求缺少主机名"))?;
        let addresses = (host, 443).to_socket_addrs_async().await?;
        Ok(stream::iter(addresses.map(|addr| addr.ip())))
    }

    async fn connect_tls(
        &self,
        uri: &Uri,
        tls: &TlsConnector,
    ) -> io::Result<Option<TlsStream<TcpStream>>> {
        let Some(host) = uri.host() else {
            return Ok(None);
        };
        let Some(alternate) = campus_address(host) else {
            return Ok(None);
        };
        if uri.port_u16().unwrap_or(443) != 443 {
            return Ok(None);
        }

        // Race through the TLS handshake, not merely the TCP connect. Both
        // paths verify the same hostname. Only the winner receives HTTP data.
        let prefer_alternate = self.prefer_alternate.borrow().contains(&alternate);
        let primary = async {
            if prefer_alternate {
                sleep(Duration::from_millis(350)).await;
            }
            let stream = TcpStream::connect((host, 443)).await?;
            tls.connect(host, stream).await.map(|s| (s, false))
        };
        let secondary = async {
            if !prefer_alternate {
                sleep(Duration::from_millis(350)).await;
            }
            let stream = alternate_stream(alternate).await?;
            tls.connect(host, stream).await.map(|s| (s, true))
        };
        let routes = future::select_ok([primary.boxed_local(), secondary.boxed_local()]);
        let ((stream, used_alternate), _) = timeout(Duration::from_secs(10), routes)
            .await
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("{host} 连接超时，请检查代理的 TUN 规则"),
                )
            })??;
        if used_alternate {
            self.prefer_alternate.borrow_mut().insert(alternate);
        } else {
            self.prefer_alternate.borrow_mut().remove(&alternate);
        }
        Ok(Some(stream))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_hosts_have_alternates() {
        assert!(campus_address("iaaa.pku.edu.cn").is_some());
        assert!(campus_address("portal.pku.edu.cn").is_some());
        for host in [
            "example.org",
            "iaaa.pku.edu.cn.example.org",
            "other.pku.edu.cn",
        ] {
            assert!(campus_address(host).is_none());
        }
    }

    #[compio::test]
    #[ignore = "read-only network test of public PKU endpoints"]
    async fn public_campus_connectivity() -> anyhow::Result<()> {
        let client = client_builder()?.build().await?;
        client.iaaa_public_key().await?;
        println!("IAAA OK");
        for host in [
            "course.pku.edu.cn",
            "portal.pku.edu.cn",
            "elective.pku.edu.cn",
        ] {
            let response = client.get_by_uri(&format!("https://{host}/")).await?;
            let status = response.status();
            println!("{host} {status}");
            assert!(status.is_success() || status.is_redirection());
        }
        Ok(())
    }
}
