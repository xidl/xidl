#[cfg(feature = "tokio")]
mod client;
#[cfg(feature = "tokio")]
mod codec;
mod error;
#[cfg(feature = "tokio")]
mod pending;
#[cfg(feature = "tokio")]
mod protocol;
#[cfg(feature = "tokio")]
mod rpc;
#[cfg(feature = "tokio")]
mod server;
/// Stream helpers for client-driven server streams and bidirectional sessions.
#[cfg(feature = "tokio")]
pub mod stream;
/// Transport listeners, framing options, and endpoint helpers.
pub mod transport;

#[cfg(feature = "tokio")]
pub use async_stream;
#[cfg(feature = "tokio")]
pub use async_trait;
#[cfg(feature = "tokio")]
pub use client::{Client, ConcurrentClient, ConcurrentClientBuilder};
pub use error::{Error, ErrorCode};
#[cfg(feature = "tokio")]
pub use futures_util;
#[cfg(feature = "tokio")]
pub(crate) use pending::{DispatcherConfig, RequestDispatcher, RpcReader, RpcWriter};
#[cfg(feature = "tokio")]
pub(crate) use protocol::{JSONRPC_VERSION, RpcError, RpcNotification, RpcRequest, RpcResponse};
#[cfg(feature = "tokio")]
pub use rpc::RpcClient;
pub use serde_json;
#[cfg(feature = "tokio")]
pub use server::{Handler, Server, ServerBuilder};
#[cfg(feature = "tokio")]
pub use tokio;
#[cfg(feature = "transport-tcp")]
pub use transport::TcpListener;
#[cfg(feature = "tokio")]
pub use transport::{BoundListener, Listener, PeerInfo, Stream, bind, connect, connect_inproc};
pub use transport::{FrameKind, TransportOptions};
#[cfg(feature = "tokio")]
pub use transport::{InprocListener, IoListener};
#[cfg(all(feature = "transport-ipc", any(unix, windows)))]
pub use transport::{IpcListener, connect_ipc};
#[cfg(feature = "transport-quic")]
pub use transport::{QuicListener, connect_quic};
#[cfg(feature = "transport-tls")]
pub use transport::{TlsListener, connect_tls};
#[cfg(feature = "transport-websocket")]
pub use transport::{WebSocketListener, connect_websocket};
/// Containers and strings preserving IDL bounds during construction and decoding.
pub use xidl_rust::{BoundExceeded, BoundedMap, BoundedString, BoundedVec};
