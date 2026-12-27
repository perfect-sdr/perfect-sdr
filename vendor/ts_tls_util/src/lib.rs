#![doc = include_str!("../README.md")]

use std::sync::Arc;

#[cfg(not(target_os = "android"))]
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, crypto::ring},
};
pub use tokio_rustls::{client::TlsStream, rustls::pki_types::ServerName};
use url::Url;

/// Establishes a TLS stream with a server over an existing connection.
///
/// See module-level documentation for information on root certificates.
pub async fn connect<Io>(server_name: ServerName<'_>, io: Io) -> std::io::Result<TlsStream<Io>>
where
    Io: AsyncRead + AsyncWrite + Unpin,
{
    connect_alpn::<Io>(server_name, io, []).await
}

/// Establishes a TLS stream with a server over an existing connection, with an optional set of
/// ALPN protocols to negotiate.
///
/// See module-level documentation for information on root certificates.
pub async fn connect_alpn<Io>(
    server_name: ServerName<'_>,
    io: Io,
    alpn: impl IntoIterator<Item = Vec<u8>>,
) -> tokio::io::Result<TlsStream<Io>>
where
    Io: AsyncRead + AsyncWrite + Unpin,
{
    #[allow(deprecated)]
    let provider = ring::default_provider();
    // TODO(npry): custom tls cert verifier to support commonname overrides and self-signed certs
    let mut rustls_config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .and_then(trust)
        .map_err(std::io::Error::other)?
        .with_no_client_auth();

    rustls_config
        .alpn_protocols
        .extend(alpn.into_iter().map(|x| x.to_owned()));

    let connector = TlsConnector::from(Arc::new(rustls_config));

    let stream = connector.connect(server_name.to_owned(), io).await?;

    Ok(stream)
}

/// If possible, converts the host portion of the given [`Url`] to a [`ServerName`] for establishing
/// TLS streams.
pub fn server_name(url: &Url) -> Option<ServerName<'_>> {
    ServerName::try_from(url.host_str()?).ok()
}

type Builder<Next> = tokio_rustls::rustls::ConfigBuilder<ClientConfig, Next>;
type Trusting = Builder<tokio_rustls::rustls::client::WantsClientCert>;
type Asking = Builder<tokio_rustls::rustls::WantsVerifier>;

#[cfg(not(target_os = "android"))]
fn trust(builder: Asking) -> Result<Trusting, tokio_rustls::rustls::Error> {
    builder.with_platform_verifier()
}

/// Whom Android trusts. Its own check needs a part in Java.
#[cfg(target_os = "android")]
fn trust(builder: Asking) -> Result<Trusting, tokio_rustls::rustls::Error> {
    use tokio_rustls::rustls::RootCertStore;
    use tokio_rustls::rustls::pki_types::{CertificateDer, pem::PemObject};

    // Since Android 14 they are renewed with the first one.
    let folders = [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ];
    let folder = folders.iter().find_map(|f| std::fs::read_dir(f).ok());
    let mut trusted = RootCertStore::empty();
    trusted.add_parsable_certificates(
        folder
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| CertificateDer::from_pem_file(file.path()).ok()),
    );
    Ok(builder.with_root_certificates(trusted))
}
