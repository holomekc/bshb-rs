//! TLS configuration: verification of the controller certificate and client authentication.
//!
//! # How the controller certificate is verified
//!
//! The controller presents a certificate chain issued by the Bosch
//! *Smart Home Controller Productive Root CA*. Its subject does not name the host the
//! client connects to (controllers are reached by a LAN IP address or a local DNS name the
//! certificate cannot know), so standard hostname verification always fails.
//!
//! Clients therefore verify the **chain** against the bundled Bosch root CA and **skip
//! the hostname check**; the TypeScript library `bosch-smart-home-bridge` does exactly
//! this (root CA passed as `ca`, `checkServerIdentity` replaced by a no-op).
//!
//! [`ServerVerification::BoschRootCa`] (the default) does the same: the chain must be
//! valid at the current time and lead to [`BOSCH_SHC_ROOT_CA_PEM`]; key usage must allow
//! server authentication; handshake signatures are verified. Only the name check is
//! skipped. This proves the peer is *a* genuine Bosch controller, not that it is *your*
//! controller; to bind to one device, pair with it over a trusted network and keep its
//! address stable.
//!
//! [`ServerVerification::Insecure`] disables all checks of the controller certificate.
//! It exists for controllers whose certificate expired while they were offline (the
//! controller renews it through the Bosch cloud). Client authentication is unaffected.

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::verify_server_cert_signed_by_trust_anchor;
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::server::ParsedCertificate;
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};

use crate::cert::ClientCertificate;
use crate::error::{Error, Result};

/// Root CA of all Bosch Smart Home Controllers
/// (`CN=Smart Home Controller Productive Root CA, O=Bosch Thermotechnik GmbH, C=DE`,
/// valid until 2035-08-14). Public certificate, identical to the one bundled with the
/// TypeScript library `bosch-smart-home-bridge`.
pub const BOSCH_SHC_ROOT_CA_PEM: &str = "-----BEGIN CERTIFICATE-----
MIIFujCCA6KgAwIBAgIUIbQ+BIVcGVD29UIe+Sv6/+Qy/OUwDQYJKoZIhvcNAQEL
BQAwYzELMAkGA1UEBhMCREUxITAfBgNVBAoMGEJvc2NoIFRoZXJtb3RlY2huaWsg
R21iSDExMC8GA1UEAwwoU21hcnQgSG9tZSBDb250cm9sbGVyIFByb2R1Y3RpdmUg
Um9vdCBDQTAeFw0xNTA4MTgwNzIwMTNaFw0zNTA4MTQwNzIwMTNaMGMxCzAJBgNV
BAYTAkRFMSEwHwYDVQQKDBhCb3NjaCBUaGVybW90ZWNobmlrIEdtYkgxMTAvBgNV
BAMMKFNtYXJ0IEhvbWUgQ29udHJvbGxlciBQcm9kdWN0aXZlIFJvb3QgQ0EwggIi
MA0GCSqGSIb3DQEBAQUAA4ICDwAwggIKAoICAQCcFmt1vu85lfXMl66Ix32tmEbc
n4bt6Oa6QIiT6zJIR2DsE85c42H8XogATWiqfp3FTbmfIIijfoj9JL6uyFkw0yrT
qfttw9KD8DRIV973F1UyAP8wPxpdt2QPJCBMmqymC6h2oT7eS6hRIMbY3SFLa5lO
4EQ10uflZnY9Yv7kTzeuEw1qWqd8kHhfDBq3k2N90oopt47ghDQ/qUmne19xp0jQ
fXFA6hfudNcU9vuZ6hvObm25++ySmRKvtuY+O/CmLVnUJngpKQWJCnYOv3/Z5StZ
5aVvLR028ozc1oqdL8fVeaJX8xIdBsSjB+gOaauEYodJzVfeLdXVb8R4CqVighci
EUuwZVhzdtA5qs2O9jLJv6JFiD+uuRn8Ip1uYiajYqkRzR2egKWFfhZvV6Yk2zuw
s8FUtagtYRwKCp+F+f+PCryLcBcnyc7iVm0Xo7kQAjzoDql4vmXQybmP6kU9qzmD
xEG02s6FHVn1X1X4htXc/+Wh0/0850T+Up2HeN+ZN92BubI8yM62mecvfx08vSb1
5AviYkQQE37KzGeKYYbciEMeVu5sLx/lN6YIcyHY5kTUsU7SCzw7vTTsNjTzuzYa
l2fudHS8lOHaAwvZP//14cM+N9beQqLzxS7jdmFQxtToyzdbgL1OekO58fiqti4W
d88bnmMBZsl3bR9b5QIDAQABo2YwZDASBgNVHRMBAf8ECDAGAQH/AgECMB0GA1Ud
DgQWBBThUGsROMNnqMhPn+qFxk8R9VdWPjAfBgNVHSMEGDAWgBThUGsROMNnqMhP
n+qFxk8R9VdWPjAOBgNVHQ8BAf8EBAMCAQYwDQYJKoZIhvcNAQELBQADggIBAEp2
bQei/KQGrnsnqugeseDVKNTOFp5o0xYz8gXEWzRCuAIo/sYKcFWziquajJWuCt/9
CexNFWkYtV95EbunyE+wijQcnOehGSZ2gWnZiQU2fu1Y4aA5g3LlB61ljnbhX4SE
tLs31iTdjPFcWMx+rsS3+qfuOiOqQbliTykG+p/ULVLLPDCmzL/MHg3w5AiGB8k5
i1npzDKJKpLFGFWEnECYKhPi93rLfdgmOEFalIoFB96/upm6bfOWbNvsdIspFVGe
3zSjWUvveHe9mm+VTq9aldwy/J0/81oFF7C5CmlB31sDwfY+qF5/mHKfPbrnWTIi
QAiZJxXrbmeWX9JVutRbokP1UTX63ghH+BNab/E1D020JVkimMf2Vg1/5WR2gdkN
S4j+f//uVKuCr7bPGWzcADeURlyCmW/O2CNfln+T/0YFg2lET9PAEDkZ7Js3I/4f
+Dy58LwjdQYI3Z6qKA9h0Cfgy6KOA8Omyw3QmdTAAd0EgABQ/vxNVL3Q4Oh8Eiff
ZVrpFWLgMxeRckHTMqG9SfGBdZQCO7XPz7mb/8Da6prEfw4VKvdh9llvatWeB1V1
vqixwFVuHIWKxIiR8GXZEjIQXBmeuzdgIceYcw12HYHLUifFozaNtjxMcPcIALKz
GrR4oS2tFVZCjwF4vPAt15fsbEx/F/NfaO6SAFz8
-----END CERTIFICATE-----
";

/// How the certificate of the controller is verified. See the [module docs](self).
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub enum ServerVerification {
    /// Verify the chain against the bundled Bosch root CA, without hostname check.
    #[default]
    BoschRootCa,
    /// Verify the chain against these roots instead, without hostname check
    /// (e.g. a test controller).
    CustomRoots(Vec<CertificateDer<'static>>),
    /// Do not verify the controller certificate at all. Use only on a trusted network.
    Insecure,
}

impl ServerVerification {
    /// [`ServerVerification::CustomRoots`] from PEM text with one or more certificates.
    pub fn custom_roots_from_pem(pem: &str) -> Result<Self> {
        let roots = parse_certificates(pem)?;
        Ok(Self::CustomRoots(roots))
    }
}

fn parse_certificates(pem: &str) -> Result<Vec<CertificateDer<'static>>> {
    let certs = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| Error::Certificate(format!("invalid CA certificate PEM: {e}")))?;
    if certs.is_empty() {
        return Err(Error::Certificate("no CA certificate in PEM".to_owned()));
    }
    Ok(certs)
}

/// The crypto provider used for all connections (ring).
///
/// ring is used instead of aws-lc-rs so the crate builds without cmake/nasm and
/// cross-compiles easily. The controller does not offer post-quantum key exchange.
#[expect(
    deprecated,
    reason = "ring provider is deprecated only for lacking post-quantum key exchange"
)]
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Builds the rustls client configuration. Presents `identity` if given.
pub(crate) fn client_config(
    verification: &ServerVerification,
    identity: Option<&ClientCertificate>,
) -> Result<ClientConfig> {
    let provider = provider();
    let verifier: Arc<dyn ServerCertVerifier> = match verification {
        ServerVerification::BoschRootCa => Arc::new(ChainOnlyVerifier::new(
            parse_certificates(BOSCH_SHC_ROOT_CA_PEM)?,
            &provider,
        )?),
        ServerVerification::CustomRoots(roots) => {
            Arc::new(ChainOnlyVerifier::new(roots.clone(), &provider)?)
        }
        ServerVerification::Insecure => Arc::new(NoServerVerification {
            algorithms: provider.signature_verification_algorithms,
        }),
    };
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(Error::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(verifier);
    let config = match identity {
        Some(identity) => builder
            .with_client_auth_cert(identity.certificate_chain()?, identity.private_key()?)
            .map_err(Error::Tls)?,
        None => builder.with_no_client_auth(),
    };
    Ok(config)
}

/// Verifies the certificate chain against fixed roots and skips the hostname check.
#[derive(Debug)]
struct ChainOnlyVerifier {
    roots: RootCertStore,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ChainOnlyVerifier {
    fn new(roots: Vec<CertificateDer<'static>>, provider: &CryptoProvider) -> Result<Self> {
        let mut store = RootCertStore::empty();
        for root in roots {
            store.add(root).map_err(Error::Tls)?;
        }
        Ok(Self {
            roots: store,
            algorithms: provider.signature_verification_algorithms,
        })
    }
}

impl ServerCertVerifier for ChainOnlyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let cert = ParsedCertificate::try_from(end_entity)?;
        verify_server_cert_signed_by_trust_anchor(
            &cert,
            &self.roots,
            intermediates,
            now,
            self.algorithms.all,
        )?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Accepts any controller certificate ([`ServerVerification::Insecure`]). Handshake
/// signatures are still checked so the TLS session itself is sound.
#[derive(Debug)]
struct NoServerVerification {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for NoServerVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    };
    use rustls::CertificateError;

    use super::*;

    struct Ca {
        der: CertificateDer<'static>,
        issuer: Issuer<'static, KeyPair>,
    }

    fn ca(name: &str) -> Ca {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::default();
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let cert = params.self_signed(&key).unwrap();
        Ca {
            der: cert.der().clone(),
            issuer: Issuer::new(params, key),
        }
    }

    /// Leaf whose name is unrelated to the host the client connects to.
    fn leaf(ca: &Ca, not_after: time::OffsetDateTime) -> CertificateDer<'static> {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(vec!["shc-serial.invalid".to_owned()]).unwrap();
        params
            .distinguished_name
            .push(DnType::CommonName, "shc-serial");
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(2);
        params.not_after = not_after;
        params.signed_by(&key, &ca.issuer).unwrap().der().clone()
    }

    fn verify(
        verifier: &dyn ServerCertVerifier,
        leaf: &CertificateDer<'_>,
    ) -> std::result::Result<(), rustls::Error> {
        let host = ServerName::try_from("192.0.2.10").unwrap();
        verifier
            .verify_server_cert(leaf, &[], &host, &[], UnixTime::now())
            .map(|_| ())
    }

    fn in_days(days: i64) -> time::OffsetDateTime {
        time::OffsetDateTime::now_utc() + time::Duration::days(days)
    }

    #[test]
    fn bundled_bosch_root_ca_parses() {
        let certs = parse_certificates(BOSCH_SHC_ROOT_CA_PEM).unwrap();
        assert_eq!(certs.len(), 1);
        ChainOnlyVerifier::new(certs, &provider()).unwrap();
    }

    #[test]
    fn accepts_chain_to_trusted_root_regardless_of_hostname() {
        let ca = ca("test root");
        let verifier = ChainOnlyVerifier::new(vec![ca.der.clone()], &provider()).unwrap();
        verify(&verifier, &leaf(&ca, in_days(30))).unwrap();
    }

    #[test]
    fn rejects_chain_to_other_root() {
        let trusted = ca("trusted root");
        let other = ca("other root");
        let verifier = ChainOnlyVerifier::new(vec![trusted.der.clone()], &provider()).unwrap();
        let err = verify(&verifier, &leaf(&other, in_days(30))).unwrap_err();
        assert_eq!(
            err,
            rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer)
        );
    }

    #[test]
    fn rejects_expired_certificate() {
        let ca = ca("test root");
        let verifier = ChainOnlyVerifier::new(vec![ca.der.clone()], &provider()).unwrap();
        let err = verify(&verifier, &leaf(&ca, in_days(-1))).unwrap_err();
        assert!(
            matches!(
                err,
                rustls::Error::InvalidCertificate(
                    CertificateError::Expired | CertificateError::ExpiredContext { .. }
                )
            ),
            "{err:?}"
        );
    }

    #[test]
    fn bosch_root_rejects_certificate_of_other_ca() {
        let other = ca("not bosch");
        let verifier = ChainOnlyVerifier::new(
            parse_certificates(BOSCH_SHC_ROOT_CA_PEM).unwrap(),
            &provider(),
        )
        .unwrap();
        assert!(verify(&verifier, &leaf(&other, in_days(30))).is_err());
    }

    #[test]
    fn insecure_accepts_anything() {
        let other = ca("whatever");
        let verifier = NoServerVerification {
            algorithms: provider().signature_verification_algorithms,
        };
        verify(&verifier, &leaf(&other, in_days(-1))).unwrap();
    }

    #[test]
    fn custom_roots_from_pem() {
        assert!(ServerVerification::custom_roots_from_pem("").is_err());
        let key = KeyPair::generate().unwrap();
        let pem = CertificateParams::default()
            .self_signed(&key)
            .unwrap()
            .pem();
        let ServerVerification::CustomRoots(roots) =
            ServerVerification::custom_roots_from_pem(&pem).unwrap()
        else {
            panic!("expected custom roots");
        };
        assert_eq!(roots.len(), 1);
    }
}
