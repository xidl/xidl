use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(feature = "transport-tcp")]
use tokio::net::TcpStream;
use xidl_jsonrpc::Client;
use xidl_jsonrpc::Error;
use xidl_jsonrpc::Handler;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct EchoHandler;

#[async_trait::async_trait]
impl Handler for EchoHandler {
    async fn handle(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        if method == "echo" {
            Ok(params)
        } else {
            Err(Error::method_not_found(method))
        }
    }
}

async fn call_echo_over_stream<S>(stream: S) -> Result<String, Error>
where
    S: xidl_jsonrpc::Stream + Unpin,
{
    let mut client = Client::new(stream);
    client
        .call::<_, String>("echo", serde_json::json!("ok"))
        .await
}

fn random_endpoint(prefix: &str) -> String {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{id}", std::process::id())
}

#[cfg(all(feature = "transport-ipc", unix))]
struct TempIpcPath {
    path: std::path::PathBuf,
}

#[cfg(all(feature = "transport-ipc", unix))]
impl TempIpcPath {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("xj-{prefix}-{}-{id}.sock", std::process::id()));
        Self { path }
    }

    fn endpoint(&self) -> String {
        format!("ipc://{}", self.path.display())
    }
}

#[cfg(all(feature = "transport-ipc", unix))]
impl Drop for TempIpcPath {
    fn drop(&mut self) {
        if std::fs::remove_file(&self.path).is_err() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn serve_on_inproc_uri() {
    let endpoint = random_endpoint("serve-on-inproc");
    let uri = format!("inproc://{endpoint}");
    let task = tokio::spawn(async move {
        xidl_jsonrpc::Server::builder()
            .with_service(EchoHandler)
            .serve_on(&uri)
            .await
    });

    let stream = xidl_jsonrpc::connect_inproc(&endpoint).expect("connect inproc");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn build_on_inproc_exposes_endpoint() {
    let endpoint = random_endpoint("build-on-inproc");
    let uri = format!("inproc://{endpoint}");
    let server = xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .with_endpoint(uri.clone())
        .build()
        .await
        .expect("build inproc server");

    assert_eq!(server.endpoint(), Some(uri.as_str()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(all(feature = "transport-ipc", unix))]
async fn serve_on_ipc_uri() {
    let ipc = TempIpcPath::new("serve-on-ipc");
    let uri = ipc.endpoint();
    let server = match xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .build_on(&uri)
        .await
    {
        Ok(server) => server,
        Err(Error::Io(err)) if err.kind() == std::io::ErrorKind::PermissionDenied => return,
        Err(err) => panic!("build ipc server: {err}"),
    };
    let connect_uri = server.endpoint().expect("ipc endpoint").to_string();
    let task = tokio::spawn(async move { server.serve().await });

    let stream = xidl_jsonrpc::connect(&connect_uri)
        .await
        .expect("connect ipc");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(all(feature = "transport-ipc", windows))]
async fn serve_on_ipc_uri() {
    let endpoint = format!("ipc://{}", random_endpoint("serve-on-ipc"));
    let server = xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .build_on(&endpoint)
        .await
        .expect("build windows ipc server");
    let connect_uri = server.endpoint().expect("ipc endpoint").to_string();
    assert!(connect_uri.starts_with(r"ipc://\\.\pipe\"));
    let task = tokio::spawn(async move { server.serve().await });

    let stream = xidl_jsonrpc::connect(&connect_uri)
        .await
        .expect("connect windows ipc");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inproc_connect_before_bind() {
    let endpoint = random_endpoint("connect-before-bind");
    let stream = xidl_jsonrpc::connect_inproc(&endpoint).expect("connect inproc");

    let call_task = tokio::spawn(async move { call_echo_over_stream(stream).await });

    let uri = format!("inproc://{endpoint}");
    let server_task = tokio::spawn(async move {
        xidl_jsonrpc::Server::builder()
            .with_service(EchoHandler)
            .serve_on(&uri)
            .await
    });

    let result = tokio::time::timeout(std::time::Duration::from_secs(2), call_task)
        .await
        .expect("rpc call timed out")
        .expect("join call task")
        .expect("rpc call failed");
    assert_eq!(result, "ok");

    server_task.abort();
    let _ = server_task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-tcp")]
async fn serve_on_tcp_uri() {
    let server = match xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .build_on("tcp://127.0.0.1:0")
        .await
    {
        Ok(server) => server,
        Err(Error::Io(err)) if err.kind() == std::io::ErrorKind::PermissionDenied => return,
        Err(err) => panic!("build tcp server: {err}"),
    };
    let endpoint = server.endpoint().expect("tcp endpoint").to_string();
    let addr = endpoint
        .strip_prefix("tcp://")
        .expect("resolved tcp endpoint prefix");
    let task = tokio::spawn(async move { server.serve().await });

    let stream = TcpStream::connect(addr).await.expect("connect tcp");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-tcp")]
async fn build_tcp_zero_exposes_bound_endpoint() {
    let server = match xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .with_endpoint("tcp://127.0.0.1:0")
        .build()
        .await
    {
        Ok(server) => server,
        Err(Error::Io(err)) if err.kind() == std::io::ErrorKind::PermissionDenied => return,
        Err(err) => panic!("build tcp server: {err}"),
    };

    let endpoint = server.endpoint().expect("tcp endpoint").to_string();
    assert!(endpoint.starts_with("tcp://127.0.0.1:"));
    assert_ne!(endpoint, "tcp://127.0.0.1:0");

    let connect_endpoint = endpoint.clone();
    let task = tokio::spawn(async move { server.serve().await });
    let stream = xidl_jsonrpc::connect(&connect_endpoint)
        .await
        .expect("connect tcp");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-websocket")]
async fn serve_on_websocket_uri() {
    let server = match xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .build_on("ws://127.0.0.1:0/rpc")
        .await
    {
        Ok(server) => server,
        Err(Error::Io(err)) if err.kind() == std::io::ErrorKind::PermissionDenied => return,
        Err(err) => panic!("build websocket server: {err}"),
    };
    let endpoint = server.endpoint().expect("websocket endpoint").to_string();
    let task = tokio::spawn(async move { server.serve().await });

    let stream = xidl_jsonrpc::connect(&endpoint)
        .await
        .expect("connect websocket");
    let result = call_echo_over_stream(stream).await.expect("rpc call");
    assert_eq!(result, "ok");

    task.abort();
    let _ = task.await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-websocket")]
async fn wss_requires_cert_and_key() {
    let endpoint = "wss://127.0.0.1:18443/rpc";
    let err = xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .serve_on(endpoint)
        .await
        .expect_err("wss should require cert and key");
    assert!(err.to_string().contains("missing tls parameter `cert`"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-tls")]
async fn tls_requires_cert_and_key() {
    let endpoint = "tls://127.0.0.1:19443";
    let err = xidl_jsonrpc::Server::builder()
        .with_service(EchoHandler)
        .serve_on(endpoint)
        .await
        .expect_err("tls should require cert and key");
    assert!(err.to_string().contains("missing tls parameter `cert`"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-websocket")]
async fn wss_connect_without_ca_uses_default_roots() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    let endpoint = format!("wss://127.0.0.1:{port}/rpc");
    let err = match xidl_jsonrpc::connect(&endpoint).await {
        Ok(_) => panic!("wss client should fail against closed local port"),
        Err(err) => err,
    };
    assert!(
        err.to_string()
            .to_lowercase()
            .contains("connection refused"),
        "expected TCP connect attempt rather than missing ca parameter, got: {err}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "transport-tls")]
async fn tls_connect_requires_ca() {
    let endpoint = "tls://127.0.0.1:19443";
    let err = match xidl_jsonrpc::connect(endpoint).await {
        Ok(_) => panic!("tls client should require ca"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("missing tls parameter `ca`"));
}
