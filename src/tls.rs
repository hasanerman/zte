use std::io::{Read, Write};
use std::net::TcpStream;

use crate::crypto::sha256;

pub trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

// zte factory certificate, the system doesn't know it
#[cfg(any(windows, target_os = "macos"))]
pub fn connect(host: &str, tcp: TcpStream) -> Result<(Box<dyn Stream>, String), String> {
    let connector = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .use_sni(false)
        .build()
        .map_err(|e| e.to_string())?;
    let stream = connector.connect(host, tcp).map_err(|e| e.to_string())?;
    let der = stream
        .peer_certificate()
        .ok()
        .flatten()
        .and_then(|c| c.to_der().ok())
        .ok_or("the router sent no certificate")?;
    Ok((Box::new(stream), sha256(&der)))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn connect(host: &str, tcp: TcpStream) -> Result<(Box<dyn Stream>, String), String> {
    use openssl::ssl::{SslConnector, SslMethod, SslOptions, SslVerifyMode};

    // SSL_OP_LEGACY_SERVER_CONNECT, old tls on the router
    const LEGACY_SERVER_CONNECT: u32 = 0x4;

    let mut builder = SslConnector::builder(SslMethod::tls_client()).map_err(|e| e.to_string())?;
    builder.set_verify(SslVerifyMode::NONE);
    builder
        .set_cipher_list("DEFAULT:@SECLEVEL=1")
        .map_err(|e| e.to_string())?;
    builder.set_options(SslOptions::from_bits_retain(LEGACY_SERVER_CONNECT.into()));
    let config = builder
        .build()
        .configure()
        .map_err(|e| e.to_string())?
        .verify_hostname(false)
        .use_server_name_indication(false);
    let stream = config.connect(host, tcp).map_err(|e| e.to_string())?;
    let der = stream
        .ssl()
        .peer_certificate()
        .and_then(|c| c.to_der().ok())
        .ok_or("the router sent no certificate")?;
    Ok((Box::new(stream), sha256(&der)))
}

#[cfg(any(windows, target_os = "macos"))]
pub fn public(host: &str, tcp: TcpStream) -> Result<Box<dyn Stream>, String> {
    let connector = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    let stream = connector.connect(host, tcp).map_err(|e| e.to_string())?;
    Ok(Box::new(stream))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn public(host: &str, tcp: TcpStream) -> Result<Box<dyn Stream>, String> {
    use openssl::ssl::{SslConnector, SslMethod};

    let connector = SslConnector::builder(SslMethod::tls_client())
        .map_err(|e| e.to_string())?
        .build();
    let stream = connector.connect(host, tcp).map_err(|e| e.to_string())?;
    Ok(Box::new(stream))
}
