//! HTTPS on Android, where reqwest's default verifier panics outside an app: it needs a Java VM.

use std::any::Any;
use std::sync::{Arc, Mutex};

use gix::protocol::transport::client::blocking_io::http;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The options gix would use for `url`, with the CA certificates read from files instead.
/// `None` when `url` is not fetched over HTTP.
pub fn transport_options(
    repo: &gix::Repository,
    url: &str,
) -> Result<Option<Box<dyn Any>>, BoxError> {
    let Some(mut options) = repo.transport_options(url, None)? else {
        return Ok(None);
    };
    if let Some(options) = options.downcast_mut::<http::Options>() {
        let certs = ca_certificates()?;
        options.backend = Some(Arc::new(Mutex::new(http::reqwest::Options {
            configure_client: Some(Box::new(move |client| {
                Ok(client.tls_certs_only(certs.iter().cloned()))
            })),
            configure_request: None,
        })));
    }
    Ok(Some(options))
}

/// The certificates in `SSL_CERT_FILE` or `SSL_CERT_DIR`, or else in Termux's bundle.
fn ca_certificates() -> Result<Vec<reqwest::Certificate>, BoxError> {
    let found = rustls_native_certs::load_native_certs();
    let certs: Vec<_> = found
        .certs
        .iter()
        .filter_map(|cert| reqwest::Certificate::from_der(cert).ok())
        .collect();
    if certs.is_empty() {
        return Err(
            "no CA certificates found; install Termux's ca-certificates or set SSL_CERT_FILE"
                .into(),
        );
    }
    Ok(certs)
}
