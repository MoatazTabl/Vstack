//! What identifies this computer, and connections that only the device can read which they are for. Nobody vouches
//! for these certificates: a device is who it says if its certificate has the fingerprint that it told before.

use std::io;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;

use ring::digest::{SHA256, digest};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring as provider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, ServerConfig, ServerConnection, SignatureScheme,
    StreamOwned,
};
use vstack_logic::state;

use super::http::Wire;

pub struct Identity {
    /// Of the certificate, as others see it.
    pub fingerprint: String,
    certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
    server: Arc<ServerConfig>,
}

impl Identity {
    /// The one that was saved, or a new one.
    pub fn open(file: &Path) -> Result<Self, String> {
        if let Some(identity) = std::fs::read(file).ok().and_then(|pem| Self::read(&pem).ok()) {
            return Ok(identity);
        }
        let pem = new().map_err(|error| error.to_string())?;
        if let Err(error) = state::write(file, &pem) {
            eprintln!("vstack: others will see this computer as a new one next time: {error}");
        }
        Self::read(pem.as_bytes())
    }

    fn read(pem: &[u8]) -> Result<Self, String> {
        let certificate = CertificateDer::from_pem_slice(pem).map_err(|error| error.to_string())?;
        let key = PrivateKeyDer::from_pem_slice(pem).map_err(|error| error.to_string())?;
        let server = ServerConfig::builder_with_provider(Arc::new(ciphers()))
            .with_safe_default_protocol_versions()
            .and_then(|config| {
                config.with_no_client_auth().with_single_cert(vec![certificate.clone()], key.clone_key())
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { fingerprint: fingerprint(&certificate), certificate, key, server: Arc::new(server) })
    }

    /// Someone connected to us.
    pub fn accept(&self, socket: TcpStream) -> io::Result<Wire> {
        let connection = ServerConnection::new(self.server.clone()).map_err(io::Error::other)?;
        Ok(Wire::Server(Box::new(StreamOwned::new(connection, socket))))
    }

    /// Connect to a device, but only if it has this fingerprint, if that is known. Returns the one it has.
    pub fn connect(&self, mut socket: TcpStream, expected: Option<&str>) -> Result<(Wire, String), Refusal> {
        let provider = Arc::new(ciphers());
        let verifier = Arc::new(Verifier(provider.clone()));
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(|config| {
                config
                    .dangerous()
                    .with_custom_certificate_verifier(verifier)
                    // Some only hear those that say who they are.
                    .with_client_auth_cert(vec![self.certificate.clone()], self.key.clone_key())
            })
            .map_err(|error| Refusal::Broken(io::Error::other(error)))?;
        let address = socket.peer_addr().map_err(Refusal::Broken)?.ip();
        let mut connection = ClientConnection::new(Arc::new(config), ServerName::IpAddress(address.into()))
            .map_err(|error| Refusal::Broken(io::Error::other(error)))?;
        while connection.is_handshaking() {
            connection.complete_io(&mut socket).map_err(Refusal::Broken)?;
        }
        let actual = connection.peer_certificates().and_then(|chain| chain.first()).map(fingerprint);
        // Checked before anything is sent.
        match actual {
            Some(actual) if expected.is_none_or(|expected| expected.eq_ignore_ascii_case(&actual)) => {
                Ok((Wire::Client(Box::new(StreamOwned::new(connection, socket))), actual))
            }
            _ => Err(Refusal::Stranger),
        }
    }
}

/// The LocalSend app has the same ones. The newer library needs more to be built, for a protection that only matters
/// for what someone records today and reads in many years.
#[allow(deprecated)]
fn ciphers() -> CryptoProvider {
    provider::default_provider()
}

pub enum Refusal {
    /// Another device than the one that was meant.
    Stranger,
    Broken(io::Error),
}

fn new() -> Result<String, rcgen::Error> {
    let key = rcgen::KeyPair::generate()?;
    let mut parameters = rcgen::CertificateParams::default();
    let mut name = rcgen::DistinguishedName::new();
    name.push(rcgen::DnType::CommonName, "LocalSend User"); // everyone has this one
    parameters.distinguished_name = name;
    parameters.not_before = rcgen::date_time_ymd(2025, 1, 1);
    parameters.not_after = rcgen::date_time_ymd(2075, 1, 1);
    Ok(parameters.self_signed(&key)?.pem() + &key.serialize_pem())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn fingerprint(certificate: &CertificateDer) -> String {
    hex(digest(&SHA256, certificate).as_ref())
}

/// Only checks that the other side has the key of the certificate it shows. Whose that is, is seen after that.
#[derive(Debug)]
struct Verifier(Arc<CryptoProvider>);

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signature, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signature, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
