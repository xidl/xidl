use super::pipe_name::WindowsPipeName;
use super::pipe_security::{WindowsConnectRetry, WindowsPipeSddl};

#[test]
fn windows_pipe_sddl_formats_owner_only_dacl_and_rejects_invalid_sids() {
    let sddl = WindowsPipeSddl::owner_only("S-1-5-21-3623811015-3361044348-30300820-1013")
        .expect("format domain user SID");
    assert_eq!(
        sddl,
        "D:P(A;;GA;;;S-1-5-21-3623811015-3361044348-30300820-1013)"
    );

    let trimmed = WindowsPipeSddl::owner_only("  S-1-5-18 \n").expect("trim whitespace");
    assert_eq!(trimmed, "D:P(A;;GA;;;S-1-5-18)");

    let wide = WindowsPipeSddl::encode_wide(&trimmed);
    assert_eq!(wide.last().copied(), Some(0));
    assert_eq!(
        String::from_utf16(&wide[..wide.len() - 1]).expect("valid utf-16"),
        trimmed
    );

    for invalid in [
        "",
        "   ",
        "WD",
        "S-1",
        "S-1-5",
        "S-1-5-",
        "S-1-5-abc",
        "S-1-5-18)(A;;GA;;;WD",
        "S-1-5-18\0",
    ] {
        let err = WindowsPipeSddl::owner_only(invalid).expect_err("invalid SID must fail");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }
}

#[test]
fn windows_connect_retry_bounds_busy_and_not_found_errors() {
    assert_eq!(
        WindowsConnectRetry::RETRY_DELAY,
        std::time::Duration::from_millis(5)
    );
    let mut retry = WindowsConnectRetry::new();
    for _ in 0..WindowsConnectRetry::MAX_BUSY_RETRIES {
        assert!(retry.should_retry(Some(WindowsConnectRetry::ERROR_PIPE_BUSY)));
    }
    assert!(!retry.should_retry(Some(WindowsConnectRetry::ERROR_PIPE_BUSY)));

    for _ in 0..WindowsConnectRetry::MAX_NOT_FOUND_RETRIES {
        assert!(retry.should_retry(Some(WindowsConnectRetry::ERROR_FILE_NOT_FOUND)));
    }
    assert!(!retry.should_retry(Some(WindowsConnectRetry::ERROR_FILE_NOT_FOUND)));

    assert!(!retry.should_retry(Some(5)));
    assert!(!retry.should_retry(None));
}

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
    let too_long_plain = "p".repeat(260);
    let too_long_prefixed = format!(r"\\.\pipe\{}", "q".repeat(250));
    for invalid in [
        "",
        "   ",
        "/",
        r"\\\",
        r"\\.\pipe\",
        r"\\.\PIPE\   ",
        r"\\.\pipe\nested\slash",
        r"\\.\pipe\nested/slash",
        r"\\remote-host\pipe\xidl-rpc",
        r"\\.\mailslot\xidl-rpc",
        "bad\0name",
        "\\\\.\\pipe\\bad\0name",
        too_long_plain.as_str(),
        too_long_prefixed.as_str(),
    ] {
        let err = WindowsPipeName::parse(invalid).expect_err("invalid pipe name must fail");
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::InvalidInput,
            "expected InvalidInput for {invalid:?}, got: {err}"
        );
    }

    let verbatim = WindowsPipeName::parse(r"\\?\PIPE\Verbatim-1").expect("verbatim local pipe");
    assert_eq!(verbatim.as_str(), r"\\.\pipe\Verbatim-1");

    let utf8 = WindowsPipeName::parse("ééééé").expect("multibyte name must not panic");
    assert_eq!(utf8.as_str(), r"\\.\pipe\ééééé");
}

#[cfg(unix)]
mod unix_tests {
    use super::super::{IpcListener, connect_ipc};
    use crate::transport::test_ipc::TempIpcPath;
    use crate::transport::{Listener, PeerInfo};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn ipc_bind_enforces_owner_only_socket_and_new_parent_dir_modes() {
        let base = TempIpcPath::new("sec");
        let existing_dir = base.path();
        std::fs::create_dir(existing_dir).expect("create existing dir");
        std::fs::set_permissions(existing_dir, std::fs::Permissions::from_mode(0o755))
            .expect("set existing dir mode");

        let nested_parent = existing_dir.join("a").join("b");
        let socket_path = nested_parent.join("s");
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

        let (mut server, peer) = listener.accept().await.expect("accept same-uid peer");
        assert!(matches!(
            peer,
            PeerInfo::Unix { uid, .. } if uid == IpcListener::current_euid()
        ));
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

    #[tokio::test]
    async fn ipc_drop_does_not_unlink_replaced_socket_with_different_inode() {
        let ipc = TempIpcPath::new("replaced-inode");
        let listener1 = IpcListener::bind(ipc.path()).expect("bind first listener");
        // Simulate another process replacing the socket at the same path.
        std::fs::remove_file(ipc.path()).expect("unlink first socket");
        let listener2 = IpcListener::bind(ipc.path()).expect("bind replacement listener");

        // Dropping the older listener must NOT remove listener2's socket.
        drop(listener1);
        assert!(
            ipc.path().exists(),
            "dropping stale listener must preserve replacement socket"
        );

        let path_str = ipc.path().to_string_lossy().into_owned();
        let client = tokio::spawn(async move {
            let mut stream = connect_ipc(&path_str)
                .await
                .expect("replacement socket must remain connectable");
            stream.write_all(b"hi").await.expect("write hi");
            stream.shutdown().await.expect("shutdown");
        });
        let (mut accepted, _) = listener2
            .accept()
            .await
            .expect("replacement listener must accept");
        let mut buf = String::new();
        accepted.read_to_string(&mut buf).await.expect("read hi");
        assert_eq!(buf, "hi");
        client.await.expect("client task");
        drop(listener2);
    }

    #[test]
    fn ipc_bind_rejects_oversized_path_without_creating_parent_dir() {
        let base = TempIpcPath::new("oversized-parent");
        let uncreated_parent = base.path().join("must-not-be-created");
        let oversized = uncreated_parent.join(format!("{}.sock", "a".repeat(120)));
        let err = IpcListener::bind(&oversized)
            .err()
            .expect("oversized unix socket path must fail");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            err.to_string().contains("sun_path"),
            "error must name sun_path limit, got: {err}"
        );
        assert!(
            !uncreated_parent.exists(),
            "parent directory must not be created for an oversized socket path"
        );

        let empty_err = IpcListener::bind("")
            .err()
            .expect("empty unix socket path must fail");
        assert_eq!(empty_err.kind(), std::io::ErrorKind::InvalidInput);

        let nul_err = IpcListener::bind("/tmp/bad\0.sock")
            .err()
            .expect("nul byte in unix socket path must fail");
        assert_eq!(nul_err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn ipc_connect_validates_empty_nul_and_oversized_paths() {
        let oversized = format!("/tmp/{}.sock", "a".repeat(120));
        for invalid in ["", "/tmp/bad\0.sock", oversized.as_str()] {
            let err = connect_ipc(invalid)
                .await
                .err()
                .expect("invalid unix ipc connect path must fail");
            assert_eq!(
                err.kind(),
                std::io::ErrorKind::InvalidInput,
                "expected InvalidInput for {invalid:?}, got: {err}"
            );
        }
    }
}

#[cfg(windows)]
mod windows_tests {
    use super::super::pipe_security::WindowsPipeSecurity;
    use super::super::{IpcListener, connect_ipc};
    use crate::transport::{Listener, PeerInfo};
    use std::os::windows::io::AsRawHandle;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::ClientOptions;

    #[tokio::test]
    async fn windows_named_pipe_accepts_multiple_clients_and_enforces_owner_only_dacl() {
        let name = format!("xidl-ipc-test-{}", std::process::id());
        let listener = IpcListener::bind(&name).expect("bind named pipe");
        assert_eq!(
            listener.endpoint().as_deref(),
            Some(format!(r"ipc://\\.\pipe\{name}").as_str())
        );

        let dup_err = IpcListener::bind(&name)
            .err()
            .expect("duplicate bind on active pipe must fail");
        assert_eq!(
            dup_err.kind(),
            std::io::ErrorKind::PermissionDenied,
            "duplicate first_pipe_instance bind must fail with access denied, got: {dup_err}"
        );

        let current_sid = WindowsPipeSecurity::current_user_sid().expect("query current user SID");
        let pipe_path = format!(r"\\.\pipe\{name}");
        let raw_client = ClientOptions::new()
            .open(&pipe_path)
            .expect("open pipe for DACL inspection");
        let dacl = WindowsPipeSecurity::query_handle_dacl_sddl(raw_client.as_raw_handle())
            .expect("query named pipe DACL");
        assert!(
            dacl.contains(&current_sid),
            "pipe DACL must include current user SID {current_sid}, got: {dacl}"
        );
        assert!(
            !dacl.contains(";;;WD)") && !dacl.contains(";;;AU)"),
            "pipe DACL must not grant Everyone or Authenticated Users, got: {dacl}"
        );
        let (_accepted, peer) = listener.accept().await.expect("accept inspection client");
        assert_eq!(
            peer,
            PeerInfo::WindowsPipe {
                pid: Some(std::process::id())
            }
        );
        drop(raw_client);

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

            let (mut server, peer) = listener.accept().await.expect("accept named pipe");
            assert_eq!(
                peer,
                PeerInfo::WindowsPipe {
                    pid: Some(std::process::id())
                }
            );
            let mut buf = [0_u8; 4];
            server.read_exact(&mut buf).await.expect("read request");
            assert_eq!(&buf, msg);
            server.write_all(&buf).await.expect("echo");
            server.flush().await.expect("flush echo");
            client_task.await.expect("client task");
        }
    }
}
