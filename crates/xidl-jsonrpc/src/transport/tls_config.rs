use std::collections::HashMap;
#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use std::fs::File;
#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use std::io::BufReader;
use std::net::SocketAddr;
#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use std::sync::Arc;

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use rustls::{ClientConfig, RootCertStore, ServerConfig};
#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
use tokio_rustls::{TlsAcceptor, TlsConnector};
use url::Url;

pub(crate) fn io_other<E: std::fmt::Display>(err: E) -> std::io::Error {
    std::io::Error::other(err.to_string())
}

pub(crate) fn socket_bind_addr(host: &str, port: u16) -> String {
    let bind_host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    format!("{bind_host}:{port}")
}

pub(crate) struct TransportUrl {
    url: Url,
    params: HashMap<String, String>,
}

impl TransportUrl {
    pub(crate) fn parse(endpoint: &str, expected_schemes: &[&str]) -> std::io::Result<Self> {
        let url = Url::parse(endpoint).map_err(io_other)?;
        if !expected_schemes
            .iter()
            .any(|scheme| *scheme == url.scheme())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsupported scheme: {}", url.scheme()),
            ));
        }
        let params = url
            .query_pairs()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Ok(Self { url, params })
    }

    #[cfg(feature = "transport-websocket")]
    pub(crate) fn scheme(&self) -> &str {
        self.url.scheme()
    }

    /// Returns the WebSocket URL with local TLS transport query parameters stripped
    /// so client filesystem paths are never transmitted in the HTTP Upgrade URI.
    #[cfg(feature = "transport-websocket")]
    pub(crate) fn sanitized_ws_url(&self) -> String {
        let mut sanitized = self.url.clone();
        let kept = self
            .url
            .query_pairs()
            .filter(|(key, _)| !matches!(key.as_ref(), "ca" | "cert" | "key" | "server_name"))
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();
        if kept.is_empty() {
            sanitized.set_query(None);
        } else {
            let mut serializer = sanitized.query_pairs_mut();
            serializer.clear();
            for (key, value) in kept {
                serializer.append_pair(&key, &value);
            }
        }
        sanitized.into()
    }

    pub(crate) fn host_port(&self) -> std::io::Result<(String, u16)> {
        let host = self.url.host_str().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "endpoint missing host")
        })?;
        let port = self.url.port_or_known_default().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "endpoint missing port")
        })?;
        Ok((host.to_string(), port))
    }

    /// Returns the URL host with surrounding IPv6 brackets stripped, when present.
    #[cfg(feature = "transport-quic")]
    pub(crate) fn host_unbracketed(&self) -> Option<&str> {
        self.url.host_str().map(Self::strip_ipv6_brackets)
    }

    /// Formats the bound endpoint with the resolved OS-assigned port and without
    /// server-side credential query parameters.
    pub(crate) fn resolved_endpoint(&self, local_addr: SocketAddr) -> String {
        let host = self
            .url
            .host_str()
            .map(str::to_string)
            .unwrap_or_else(|| local_addr.ip().to_string());
        let authority = socket_bind_addr(&host, local_addr.port());
        let path = match self.url.path() {
            "" | "/" => "",
            other => other,
        };
        format!("{}://{authority}{path}", self.url.scheme())
    }

    #[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
    pub(crate) fn bind_addr(&self) -> std::io::Result<String> {
        let (host, port) = self.host_port()?;
        Ok(socket_bind_addr(&host, port))
    }

    #[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
    pub(crate) fn required_param(&self, key: &str, env: &str) -> std::io::Result<String> {
        self.params
            .get(key)
            .cloned()
            .or_else(|| std::env::var(env).ok())
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("missing tls parameter `{key}` (or env `{env}`)"),
                )
            })
    }

    #[cfg(feature = "transport-websocket")]
    pub(crate) fn optional_param_or_env(&self, key: &str, env: &str) -> Option<String> {
        self.params
            .get(key)
            .cloned()
            .or_else(|| std::env::var(env).ok())
    }

    #[cfg(feature = "transport-tls")]
    pub(crate) fn optional_param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    #[cfg(feature = "transport-quic")]
    pub(crate) fn param_or_env_or(&self, key: &str, env: &str, default: &str) -> String {
        self.params
            .get(key)
            .cloned()
            .or_else(|| std::env::var(env).ok())
            .unwrap_or_else(|| default.to_string())
    }

    pub(crate) fn strip_ipv6_brackets(host: &str) -> &str {
        host.strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(host)
    }
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
fn load_certs(path: &str) -> std::io::Result<Vec<CertificateDer<'static>>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let certs = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(io_other)?;
    if certs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("no certificates found in {path}"),
        ));
    }
    Ok(certs)
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
fn load_private_key(path: &str) -> std::io::Result<PrivateKeyDer<'static>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    if let Some(key) = rustls_pemfile::private_key(&mut reader).map_err(io_other)? {
        return Ok(key);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!("no private key found in {path}"),
    ))
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
pub(crate) async fn build_server_acceptor(
    cert_path: &str,
    key_path: &str,
) -> std::io::Result<TlsAcceptor> {
    let cert_path = cert_path.to_string();
    let key_path = key_path.to_string();
    tokio::task::spawn_blocking(move || {
        let certs = load_certs(&cert_path)?;
        let key = load_private_key(&key_path)?;
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(io_other)?;
        Ok(TlsAcceptor::from(Arc::new(config)))
    })
    .await
    .map_err(io_other)?
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
pub(crate) async fn build_client_config(ca_path: &str) -> std::io::Result<Arc<ClientConfig>> {
    let ca_path = ca_path.to_string();
    tokio::task::spawn_blocking(move || {
        let mut roots = RootCertStore::empty();
        for cert in load_certs(&ca_path)? {
            roots.add(cert).map_err(io_other)?;
        }
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(config))
    })
    .await
    .map_err(io_other)?
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
pub(crate) async fn build_client_connector(ca_path: &str) -> std::io::Result<TlsConnector> {
    Ok(TlsConnector::from(build_client_config(ca_path).await?))
}

#[cfg(any(feature = "transport-tls", feature = "transport-websocket"))]
pub(crate) fn server_name(
    host: &str,
    override_name: Option<&str>,
) -> std::io::Result<ServerName<'static>> {
    let name = TransportUrl::strip_ipv6_brackets(override_name.unwrap_or(host)).to_string();
    ServerName::try_from(name).map_err(io_other)
}
