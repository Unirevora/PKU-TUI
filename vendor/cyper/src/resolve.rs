use std::{fmt::Debug, net::IpAddr};

use futures_util::{
    FutureExt, Stream, StreamExt, TryFutureExt, future::LocalBoxFuture, stream::LocalBoxStream,
};
use http::Uri;
use send_wrapper::SendWrapper;

use crate::sync::shared::Shared;

#[cfg(tls)]
use compio::{
    net::TcpStream,
    tls::{TlsConnector, TlsStream},
};

#[allow(async_fn_in_trait)]
/// Trait for customizing DNS resolution in cyper.
pub trait Resolve {
    /// The error type when DNS resolution failed.
    type Err: Into<crate::Error>;

    /// Performs DNS resolution on a [`Uri`] and return a [`Stream`] of
    /// [`IpAddr`].
    async fn resolve(&self, uri: &Uri) -> Result<impl Stream<Item = IpAddr> + '_, Self::Err>;

    /// Optionally establish a TLS connection using the client's connector.
    /// Returning None retains the default resolver and connection behavior.
    #[cfg(tls)]
    async fn connect_tls(
        &self,
        _uri: &Uri,
        _tls: &TlsConnector,
    ) -> Result<Option<TlsStream<TcpStream>>, Self::Err> {
        Ok(None)
    }
}

#[derive(Clone)]
pub(crate) struct SharedResolver(SendWrapper<Shared<dyn TypeErasedResolve>>);

impl SharedResolver {
    pub(crate) fn new<R: Resolve + 'static>(resolver: R) -> Self {
        Self(SendWrapper::new(Shared::new(resolver)))
    }

    #[cfg(tls)]
    pub(crate) async fn connect_tls(
        &self,
        uri: &Uri,
        tls: &TlsConnector,
    ) -> crate::Result<Option<TlsStream<TcpStream>>> {
        self.0.connect_tls(uri, tls).await
    }

    pub(crate) async fn resolve<'a>(
        &'a self,
        uri: &'a Uri,
    ) -> Result<impl Stream<Item = IpAddr> + 'a, crate::Error> {
        self.0.type_erased_resolve(uri).await
    }
}

impl Debug for SharedResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_tuple("SharedResolver").finish()
    }
}

trait TypeErasedResolve {
    #[cfg(tls)]
    fn connect_tls<'a>(
        &'a self,
        uri: &'a Uri,
        tls: &'a TlsConnector,
    ) -> LocalBoxFuture<'a, crate::Result<Option<TlsStream<TcpStream>>>>;

    fn type_erased_resolve<'a>(
        &'a self,
        uri: &'a Uri,
    ) -> LocalBoxFuture<'a, Result<LocalBoxStream<'a, IpAddr>, crate::Error>>;
}

impl<T: Resolve> TypeErasedResolve for T {
    #[cfg(tls)]
    fn connect_tls<'a>(
        &'a self,
        uri: &'a Uri,
        tls: &'a TlsConnector,
    ) -> LocalBoxFuture<'a, crate::Result<Option<TlsStream<TcpStream>>>> {
        Resolve::connect_tls(self, uri, tls)
            .map_err(Into::into)
            .boxed_local()
    }

    fn type_erased_resolve<'a>(
        &'a self,
        uri: &'a Uri,
    ) -> LocalBoxFuture<'a, Result<LocalBoxStream<'a, IpAddr>, crate::Error>> {
        self.resolve(uri)
            .map_err(Into::into)
            .map_ok(|stream| stream.boxed_local())
            .boxed_local()
    }
}

#[cfg(feature = "hickory-dns")]
mod hickory {
    use std::net::IpAddr;

    use cyper_hickory::CompioConnectionProvider;
    use futures_util::Stream;
    use hickory_resolver::Resolver;
    use http::Uri;

    pub struct HickoryResolver(Resolver<CompioConnectionProvider>);

    impl HickoryResolver {
        pub fn new() -> crate::Result<Self> {
            Ok(Self(
                Resolver::builder(CompioConnectionProvider::default())?.build()?,
            ))
        }
    }

    impl super::Resolve for HickoryResolver {
        type Err = crate::Error;

        async fn resolve(&self, uri: &Uri) -> Result<impl Stream<Item = IpAddr> + '_, Self::Err> {
            let host = match uri.host() {
                Some(host) => host,
                None => return Err(crate::Error::InvalidUrl(url::Url::parse(&uri.to_string())?)),
            };
            let lookup = self.0.lookup_ip(host).await?;
            Ok(futures_util::stream::iter(
                lookup.iter().collect::<Vec<_>>(),
            ))
        }
    }
}

#[cfg(feature = "hickory-dns")]
pub(crate) use hickory::HickoryResolver;
