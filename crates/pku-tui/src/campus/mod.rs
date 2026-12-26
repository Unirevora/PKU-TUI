//! Shared campus protocols, configuration and storage. Adapted from sshwy/pku3b
//! under the MIT license. See THIRD_PARTY_LICENSES.md.
pub mod api;
pub mod config;
pub mod filename;
pub mod http;
mod multipart;
pub mod pdf;
mod qs;
pub mod ttshitu;
pub mod utils;

pub async fn send_bark_notification(token: &str, title: &str, body: &str) -> anyhow::Result<()> {
    let client = cyper::Client::new()?;
    let url = format!(
        "https://api.day.app/{}/{}/{}",
        urlencoding::encode(token),
        urlencoding::encode(title),
        urlencoding::encode(body)
    );

    let response = client.get(url)?.send().await?;

    if response.status().is_success() {
        Ok(())
    } else {
        anyhow::bail!("Bark 通知发送失败: HTTP {}", response.status())
    }
}
