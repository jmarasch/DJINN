//! Connections to another DJINN that trust its certificate by fingerprint
//! rather than a certificate authority: nodes to their Main, and linked
//! servers to each other. The first connection notes what it saw; after
//! that only the pinned certificate is accepted.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

/// Accepts the other server's certificate if it's the pinned one, or (the
/// first time, nothing pinned) whatever it is, noting what it saw. The handshake's
/// signatures are still checked, so whoever answers must hold the
/// certificate's key.
#[derive(Debug)]
struct Pin {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fingerprint = crate::security::hex(&Sha256::digest(end_entity.as_ref()));
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(fingerprint.clone());
        }
        match &self.expected {
            Some(expected) if *expected != fingerprint => Err(rustls::Error::General(
                "the server's certificate changed".into(),
            )),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A client that only talks to the pinned certificate (any, the first time,
/// noting it in `seen`). `timeout` None for answers that never end (a
/// stalled read still fails after a while).
pub fn client(
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    timeout: Option<Duration>,
    agent: &'static str,
) -> anyhow::Result<reqwest::Client> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin {
            expected,
            seen,
            provider,
        }))
        .with_no_client_auth();
    let builder = reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(agent);
    let builder = match timeout {
        Some(timeout) => builder.timeout(timeout),
        None => builder.read_timeout(Duration::from_secs(10)),
    };
    Ok(builder.build()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pinned_certificate_passes_and_the_first_look_is_noted() {
        let seen = Arc::new(Mutex::new(None));
        let pin = Pin {
            expected: Some("00".repeat(32)),
            seen,
            provider: Arc::new(rustls::crypto::ring::default_provider()),
        };
        let cert = CertificateDer::from(vec![1u8, 2, 3]);
        let name = ServerName::try_from("main").unwrap();
        assert!(pin
            .verify_server_cert(&cert, &[], &name, &[], UnixTime::now())
            .is_err());
        let open = Pin {
            expected: None,
            ..pin
        };
        assert!(open
            .verify_server_cert(&cert, &[], &name, &[], UnixTime::now())
            .is_ok());
        assert!(
            open.seen.lock().unwrap().is_some(),
            "the first look is noted"
        );
        assert!(client(None, Arc::new(Mutex::new(None)), None, "test").is_ok());
    }
}
