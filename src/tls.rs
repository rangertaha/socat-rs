//! TLS for OPENSSL and OPENSSL-LISTEN, with rustls.

use std::fs;
use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::WebPkiClientVerifier;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, OtherError,
    RootCertStore, ServerConfig, SignatureScheme,
};

use crate::address::Opts;

// ring builds with a plain C compiler for static musl binaries; rustls
// marks it deprecated only because it lacks post-quantum key exchange.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn certs(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let data = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let list: Vec<_> = CertificateDer::pem_slice_iter(&data)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{path}: {e}"))?;
    if list.is_empty() {
        return Err(format!("{path}: no certificate found"));
    }
    Ok(list)
}

fn key(path: &str) -> Result<PrivateKeyDer<'static>, String> {
    let data = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    PrivateKeyDer::from_pem_slice(&data).map_err(|e| format!("{path}: no private key found ({e})"))
}

/// Trusted roots: the cafile, or the system's certificates. Also returns
/// the cafile's certificates themselves, which are trusted as peer
/// certificates even when they are marked as CAs, as OpenSSL does for
/// self-signed certificates made with `openssl req -x509`.
fn roots(cafile: Option<&str>) -> Result<(RootCertStore, Vec<CertificateDer<'static>>), String> {
    let mut store = RootCertStore::empty();
    let mut pinned = Vec::new();
    match cafile {
        Some(path) => {
            for c in certs(path)? {
                store.add(c.clone()).map_err(|e| format!("{path}: {e}"))?;
                pinned.push(c);
            }
        }
        None => {
            let found = rustls_native_certs::load_native_certs();
            let (added, _) = store.add_parsable_certificates(found.certs);
            if added == 0 {
                return Err("no system CA certificates found; use option cafile".to_string());
            }
        }
    }
    Ok((store, pinned))
}

/// The peer certificate was rejected only for being a CA certificate, and
/// it is one of the cafile's own certificates.
fn pinned_ca(
    err: &rustls::Error,
    end_entity: &CertificateDer<'_>,
    pinned: &[CertificateDer<'static>],
) -> bool {
    let ca_as_leaf = match err {
        rustls::Error::InvalidCertificate(CertificateError::Other(OtherError(e))) => matches!(
            e.downcast_ref::<webpki::Error>(),
            Some(webpki::Error::CaUsedAsEndEntity)
        ),
        _ => false,
    };
    ca_as_leaf && pinned.iter().any(|c| c.as_ref() == end_entity.as_ref())
}

/// The certificate chain and key from `cert` (and `key`, else the key in
/// the cert file).
fn identity(
    o: &Opts,
) -> Result<Option<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)>, String> {
    let Some(cert) = &o.cert else {
        if o.key.is_some() {
            return Err("option key needs option cert".to_string());
        }
        return Ok(None);
    };
    let chain = certs(cert)?;
    let k = key(o.key.as_deref().unwrap_or(cert))?;
    Ok(Some((chain, k)))
}

/// Strips the brackets of an IPv6 literal.
pub fn bare_host(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host)
}

/// Client configuration and the name sent as SNI. The peer certificate is
/// checked against `commonname` if given, else against `host`.
pub fn client(o: &Opts, host: &str) -> Result<(Arc<ClientConfig>, ServerName<'static>), String> {
    let p = provider();
    let check = o
        .commonname
        .as_deref()
        .unwrap_or(bare_host(host))
        .to_string();
    let check_name = ServerName::try_from(check.clone())
        .map_err(|_| format!("invalid host name \"{check}\""))?;
    let sni = o.snihost.as_deref().unwrap_or(&check).to_string();
    let sni_name =
        ServerName::try_from(sni.clone()).map_err(|_| format!("invalid host name \"{sni}\""))?;
    let verifier: Arc<dyn ServerCertVerifier> = if o.verify.unwrap_or(true) {
        let (store, pinned) = roots(o.cafile.as_deref())?;
        let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(store), p.clone())
            .build()
            .map_err(|e| e.to_string())?;
        Arc::new(NameCheck {
            inner,
            name: check_name,
            pinned,
        })
    } else {
        Arc::new(NoCheck(p.clone()))
    };
    let builder = ClientConfig::builder_with_provider(p)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(verifier);
    let mut cfg = match identity(o)? {
        Some((chain, k)) => builder
            .with_client_auth_cert(chain, k)
            .map_err(|e| e.to_string())?,
        None => builder.with_no_client_auth(),
    };
    cfg.enable_sni = !o.no_sni;
    Ok((Arc::new(cfg), sni_name))
}

/// Server configuration. With verify (the default) the client must show a
/// certificate signed by a CA in `cafile` (or the system's).
pub fn server(o: &Opts) -> Result<Arc<ServerConfig>, String> {
    let p = provider();
    let Some((chain, k)) = identity(o)? else {
        return Err("OPENSSL-LISTEN needs option cert".to_string());
    };
    let builder = ServerConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let builder = if o.verify.unwrap_or(true) {
        let (store, pinned) = roots(o.cafile.as_deref())?;
        let inner = WebPkiClientVerifier::builder_with_provider(Arc::new(store), p)
            .build()
            .map_err(|e| e.to_string())?;
        builder.with_client_cert_verifier(Arc::new(ClientCheck { inner, pinned }))
    } else {
        builder.with_no_client_auth()
    };
    let cfg = builder
        .with_single_cert(chain, k)
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(cfg))
}

/// Checks the server certificate against a fixed name (commonname) rather
/// than the name sent as SNI.
#[derive(Debug)]
struct NameCheck {
    inner: Arc<WebPkiServerVerifier>,
    name: ServerName<'static>,
    pinned: Vec<CertificateDer<'static>>,
}

impl ServerCertVerifier for NameCheck {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match self
            .inner
            .verify_server_cert(end_entity, intermediates, &self.name, ocsp, now)
        {
            Err(e) if pinned_ca(&e, end_entity, &self.pinned) => {
                let cert = webpki::EndEntityCert::try_from(end_entity).map_err(|_| e.clone())?;
                cert.verify_is_valid_for_subject_name(&self.name)
                    .map_err(|_| {
                        rustls::Error::InvalidCertificate(CertificateError::NotValidForName)
                    })?;
                Ok(ServerCertVerified::assertion())
            }
            r => r,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// Checks client certificates, also taking the cafile's own certificates.
#[derive(Debug)]
struct ClientCheck {
    inner: Arc<dyn ClientCertVerifier>,
    pinned: Vec<CertificateDer<'static>>,
}

impl ClientCertVerifier for ClientCheck {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        self.inner.root_hint_subjects()
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        match self
            .inner
            .verify_client_cert(end_entity, intermediates, now)
        {
            Err(e) if pinned_ca(&e, end_entity, &self.pinned) => {
                Ok(ClientCertVerified::assertion())
            }
            r => r,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// verify=0: accepts any server certificate, still checking that the
/// handshake is signed by its key.
#[derive(Debug)]
struct NoCheck(Arc<CryptoProvider>);

impl ServerCertVerifier for NoCheck {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets() {
        assert_eq!(bare_host("[::1]"), "::1");
        assert_eq!(bare_host("::1"), "::1");
        assert_eq!(bare_host("example.com"), "example.com");
    }

    #[test]
    fn missing_files() {
        let o = Opts {
            cafile: Some("/nonexistent/ca.pem".into()),
            ..Opts::default()
        };
        assert!(
            client(&o, "localhost")
                .unwrap_err()
                .contains("/nonexistent/ca.pem")
        );
        let o = Opts::default();
        assert_eq!(server(&o).unwrap_err(), "OPENSSL-LISTEN needs option cert");
        let o = Opts {
            key: Some("k.pem".into()),
            ..Opts::default()
        };
        assert!(server(&o).unwrap_err().contains("needs option cert"));
    }

    #[test]
    fn bad_names() {
        let o = Opts {
            verify: Some(false),
            ..Opts::default()
        };
        assert!(
            client(&o, "bad name!")
                .unwrap_err()
                .contains("invalid host name")
        );
        let o = Opts {
            verify: Some(false),
            snihost: Some("bad sni!".into()),
            ..Opts::default()
        };
        assert!(client(&o, "localhost").unwrap_err().contains("bad sni"));
    }

    #[test]
    fn no_verify_client() {
        let o = Opts {
            verify: Some(false),
            no_sni: true,
            ..Opts::default()
        };
        let (cfg, name) = client(&o, "[::1]").unwrap();
        assert!(!cfg.enable_sni);
        assert!(matches!(name, ServerName::IpAddress(_)));
    }

    #[test]
    fn empty_pem() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("empty.pem");
        std::fs::write(&f, "nothing here\n").unwrap();
        let p = f.to_str().unwrap();
        assert!(certs(p).unwrap_err().contains("no certificate"));
        assert!(key(p).unwrap_err().contains("no private key"));
    }
}
