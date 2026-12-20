#[cfg(feature = "tokio")]
mod client;
#[cfg(feature = "tokio")]
mod codec;
mod error;
#[cfg(feature = "tokio")]
mod pending;
mod protocol;
#[cfg(feature = "tokio")]
mod rpc;
#[cfg(feature = "tokio")]
mod server;
/// Stream helpers for client-driven server streams and bidirectional sessions.
#[cfg(feature = "tokio")]
pub mod stream;

#[cfg(feature = "tokio")]
pub use client::{Client, ConcurrentClient};
pub use error::{Error, ErrorCode};
#[cfg(feature = "tokio")]
pub(crate) use pending::{Pending, PendingRequest};
pub use protocol::FrameKind;
#[cfg(feature = "tokio")]
pub(crate) use protocol::{JSONRPC_VERSION, RpcError, RpcRequest, RpcResponse};
#[cfg(feature = "tokio")]
pub use rpc::RpcClient;
#[cfg(feature = "tokio")]
pub use server::{Handler, Server, ServerBuilder};
/// Transport listeners and endpoint helpers.
#[cfg(feature = "tokio")]
pub mod transport;
pub use futures_util;
#[cfg(feature = "transport-tcp")]
pub use transport::TcpListener;
#[cfg(feature = "tokio")]
pub use transport::{BoundListener, Listener, Stream, bind, connect, connect_inproc};
#[cfg(feature = "tokio")]
pub use transport::{InprocListener, IoListener};
#[cfg(all(feature = "transport-ipc", unix))]
pub use transport::{IpcListener, connect_ipc};
#[cfg(feature = "transport-quic")]
pub use transport::{QuicListener, connect_quic};
#[cfg(feature = "transport-tls")]
pub use transport::{TlsListener, connect_tls};
#[cfg(feature = "transport-websocket")]
pub use transport::{WebSocketListener, connect_websocket};
pub use xidl_rust::deserialize_closed;
/// Containers and strings preserving IDL bounds during construction and decoding.
pub use xidl_rust::{BoundExceeded, BoundedMap, BoundedString, BoundedVec};
