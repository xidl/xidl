use super::pipe_name::WindowsPipeName;

#[test]
fn windows_pipe_name_preserves_prefixed_names_case_insensitively() {
    let exact = WindowsPipeName::parse(r"\\.\pipe\xidl-rpc").expect("parse prefixed pipe");
    assert_eq!(exact.as_str(), r"\\.\pipe\xidl-rpc");
    assert_eq!(exact.endpoint(), r"ipc://\\.\pipe\xidl-rpc");

    let upper = WindowsPipeName::parse(r"\\.\PIPE\MixedCase-1").expect("parse uppercase prefix");
    assert_eq!(upper.as_str(), r"\\.\pipe\MixedCase-1");

    let roundtrip = WindowsPipeName::parse(exact.as_str()).expect("idempotent parse");
    assert_eq!(roundtrip, exact);
}

#[test]
fn windows_pipe_name_normalizes_plain_names_and_paths() {
    let simple = WindowsPipeName::parse("xidl-rpc-123").expect("parse simple name");
    assert_eq!(simple.as_str(), r"\\.\pipe\xidl-rpc-123");

    let unix_path = WindowsPipeName::parse("/tmp/xidl/dev.sock").expect("parse unix path");
    assert_eq!(unix_path.as_str(), r"\\.\pipe\tmp-xidl-dev.sock");

    let win_path = WindowsPipeName::parse(r"C:\Users\alice\rpc.sock").expect("parse windows path");
    assert_eq!(win_path.as_str(), r"\\.\pipe\C--Users-alice-rpc.sock");

    let trimmed = WindowsPipeName::parse("///nested/name///").expect("parse trimmed slashes");
    assert_eq!(trimmed.as_str(), r"\\.\pipe\nested-name");
}

#[test]
fn windows_pipe_name_rejects_empty_and_invalid_inputs() {
    for invalid in [
        "",
        "   ",
        "/",
        r"\\\",
        r"\\.\pipe\",
        r"\\.\PIPE\   ",
        "bad\0name",
        "\\\\.\\pipe\\bad\0name",
    ] {
        let err = WindowsPipeName::parse(invalid).expect_err("invalid pipe name must fail");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    let utf8 = WindowsPipeName::parse("ééééé").expect("multibyte name must not panic");
    assert_eq!(utf8.as_str(), r"\\.\pipe\ééééé");
}

#[cfg(unix)]
mod unix_tests {
    use super::super::{IpcListener, connect_ipc};
    use crate::transport::Listener;
    use crate::transport::test_ipc::TempIpcPath;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn ipc_bind_enforces_owner_only_socket_and_new_parent_dir_modes() {
        let base = TempIpcPath::new("secure-parent");
        let existing_dir = base.path();
        std::fs::create_dir(existing_dir).expect("create existing dir");
        std::fs::set_permissions(existing_dir, std::fs::Permissions::from_mode(0o755))
            .expect("set existing dir mode");

        let nested_parent = existing_dir.join("nested").join("run");
        let socket_path = nested_parent.join("rpc.sock");
        let listener = IpcListener::bind(&socket_path).expect("bind secured ipc socket");

        let existing_mode = std::fs::metadata(existing_dir)
            .expect("existing dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            existing_mode, 0o755,
            "pre-existing parent directory permissions must not be modified"
        );

        let parent_mode = std::fs::metadata(&nested_parent)
            .expect("new parent metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(parent_mode, 0o700);

        let socket_mode = std::fs::metadata(&socket_path)
            .expect("socket metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(socket_mode, 0o600);

        let path_str = socket_path.to_string_lossy().into_owned();
        let client_task = tokio::spawn(async move {
            let mut client = connect_ipc(&path_str).await.expect("connect same-uid peer");
            client.write_all(b"ping").await.expect("write ping");
            client.flush().await.expect("flush ping");
            let mut reply = [0_u8; 4];
            client.read_exact(&mut reply).await.expect("read pong");
            assert_eq!(&reply, b"pong");
        });

        let (mut server, _peer) = listener.accept().await.expect("accept same-uid peer");
        let mut req = [0_u8; 4];
        server.read_exact(&mut req).await.expect("read ping");
        assert_eq!(&req, b"ping");
        server.write_all(b"pong").await.expect("write pong");
        server.flush().await.expect("flush pong");
        client_task.await.expect("client task");
        drop(listener);
    }

    #[tokio::test]
    async fn ipc_accept_drops_unauthorized_uid_and_keeps_listening() {
        let ipc = TempIpcPath::new("uid-reject");
        let wrong_uid = IpcListener::current_euid().wrapping_add(1);
        let listener = IpcListener::bind(ipc.path())
            .expect("bind ipc socket")
            .with_expected_uid(wrong_uid);
        let path_str = ipc.path().to_string_lossy().into_owned();

        let accept_task = tokio::spawn(async move { listener.accept().await });

        for _ in 0..2 {
            let mut client = connect_ipc(&path_str).await.expect("connect to socket");
            let mut buf = [0_u8; 16];
            let read = tokio::time::timeout(Duration::from_secs(2), client.read(&mut buf))
                .await
                .expect("unauthorized peer must be closed promptly")
                .expect("read eof from dropped peer");
            assert_eq!(read, 0, "unauthorized peer stream must be dropped");
            assert!(
                !accept_task.is_finished(),
                "rejecting an unauthorized peer must not terminate the listener"
            );
        }

        accept_task.abort();
        let _ = accept_task.await;
    }
}

#[cfg(windows)]
mod windows_tests {
    use super::super::{IpcListener, connect_ipc};
    use crate::transport::Listener;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn windows_named_pipe_accepts_multiple_clients_and_rejects_duplicate_bind() {
        let name = format!("xidl-ipc-test-{}", std::process::id());
        let listener = IpcListener::bind(&name).expect("bind named pipe");
        assert_eq!(
            listener.endpoint().as_deref(),
            Some(format!(r"ipc://\\.\pipe\{name}").as_str())
        );

        assert!(
            IpcListener::bind(&name).is_err(),
            "duplicate bind on active pipe must fail"
        );

        for msg in [b"one!", b"two!"] {
            let target = name.clone();
            let client_task = tokio::spawn(async move {
                let mut client = connect_ipc(&target).await.expect("connect named pipe");
                client.write_all(msg).await.expect("write");
                client.flush().await.expect("flush");
                let mut reply = [0_u8; 4];
                client.read_exact(&mut reply).await.expect("read reply");
                assert_eq!(&reply, msg);
            });

            let (mut server, _peer) = listener.accept().await.expect("accept named pipe");
            let mut buf = [0_u8; 4];
            server.read_exact(&mut buf).await.expect("read request");
            assert_eq!(&buf, msg);
            server.write_all(&buf).await.expect("echo");
            server.flush().await.expect("flush echo");
            client_task.await.expect("client task");
        }
    }
}
