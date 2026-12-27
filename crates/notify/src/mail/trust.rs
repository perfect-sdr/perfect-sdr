// SPDX-License-Identifier: MPL-2.0

//! Which servers are believed to be who they say.

use std::sync::Arc;

use rustls::ClientConfig;

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    // Deprecated because it has no keys that withstand a quantum computer. The other choice needs more tools to build.
    #[expect(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(provider)
}

/// Those that the system trusts.
#[cfg(not(target_os = "android"))]
pub fn config() -> Result<ClientConfig, rustls::Error> {
    use rustls_platform_verifier::BuilderVerifierExt;

    let builder = ClientConfig::builder_with_provider(provider());
    Ok(builder
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth())
}

/// Those that Android trusts. Its own check needs a part in Java.
#[cfg(target_os = "android")]
pub fn config() -> Result<ClientConfig, rustls::Error> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;

    // Since Android 14 they are renewed with the first one.
    let folders = [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ];
    let folder = folders.iter().find_map(|f| std::fs::read_dir(f).ok());
    let files = folder.into_iter().flatten().flatten();
    let certificates = files
        .filter_map(|file| std::fs::read(file.path()).ok())
        .filter_map(|text| CertificateDer::from_pem_slice(&text).ok());
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(certificates);
    with_roots(roots)
}

/// Only the ones in the store.
#[cfg(any(test, target_os = "android"))]
pub fn with_roots(roots: rustls::RootCertStore) -> Result<ClientConfig, rustls::Error> {
    Ok(ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}
