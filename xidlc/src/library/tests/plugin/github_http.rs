//! HTTP integration tests for [`GithubPluginSource`] against a local loopback server.

use super::support::{archive_name, digest, exact, pack, plugin_err};
use crate::library::PluginRepo;
use crate::library::plugin::{GithubPluginSource, PluginCache, PluginSource};
use crate::library::toolchain::{KNOWN_TARGET_TRIPLES, target_triple};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct MockGithubServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl MockGithubServer {
    fn start(routes: BTreeMap<String, Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("mock server addr");
        let shutdown = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server_shutdown = Arc::clone(&shutdown);
        let server_requests = Arc::clone(&requests);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if server_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                let Some(path) = Self::read_request_path(&mut stream) else {
                    continue;
                };
                {
                    server_requests
                        .lock()
                        .expect("request log")
                        .push(path.clone());
                }
                let response = match routes.get(&path) {
                    Some(body) => {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        [header.into_bytes(), body.clone()].concat()
                    }
                    None => {
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    }
                };
                let _ = stream.write_all(&response);
                let _ = stream.flush();
            }
        });
        Self {
            addr,
            shutdown,
            requests,
            handle: Some(handle),
        }
    }

    fn web_url(&self) -> String {
        format!("http://{}/web", self.addr)
    }

    fn api_url(&self) -> String {
        format!("http://{}/api", self.addr)
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("request log").clone()
    }

    fn read_request_path(stream: &mut TcpStream) -> Option<String> {
        const MAX_HEADER_BYTES: usize = 64 * 1024;
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).ok()?;
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            if buffer.windows(4).any(|window| window == b"\r\n\r\n")
                || buffer.len() >= MAX_HEADER_BYTES
            {
                break;
            }
        }
        let header = String::from_utf8_lossy(&buffer);
        let first_line = header.lines().next()?;
        first_line.split_whitespace().nth(1).map(str::to_string)
    }
}

impl Drop for MockGithubServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            if thread::panicking() {
                let _ = handle.join();
            } else {
                handle.join().expect("mock github server thread panicked");
            }
        }
    }
}

#[test]
fn github_plugin_source_resolves_all_target_checksums_over_http() {
    let bin = "xidl-typescript-rest-adapters";
    let tag = "v0.3.0";
    let host_triple = target_triple().expect("supported test platform");
    let host_bytes = pack(bin);
    let host_digest = digest(&host_bytes);
    let host_archive = archive_name(bin);

    let mut routes = BTreeMap::new();
    let mut expected = BTreeMap::new();
    let mut asset_entries = Vec::new();
    for &triple in KNOWN_TARGET_TRIPLES {
        let is_windows = triple.contains("windows");
        let ext = if is_windows { "zip" } else { "tar.gz" };
        let archive = format!("{bin}-{triple}.{ext}");
        let sidecar_name = if is_windows {
            format!("{archive}.sha256")
        } else {
            format!("{bin}-{triple}.sha256")
        };
        asset_entries.push(serde_json::json!({ "name": archive }));
        asset_entries.push(serde_json::json!({ "name": sidecar_name }));
        let sha = if triple == host_triple {
            routes.insert(
                format!("/web/xidl/xidl-community/releases/download/{tag}/{host_archive}"),
                host_bytes.clone(),
            );
            host_digest.clone()
        } else {
            digest(format!("payload-{triple}").as_bytes())
        };
        let sidecar_text = if is_windows {
            format!("{sha} *{archive}\n")
        } else {
            format!("{sha}  {archive}\n")
        };
        routes.insert(
            format!("/web/xidl/xidl-community/releases/download/{tag}/{sidecar_name}"),
            sidecar_text.into_bytes(),
        );
        expected.insert(triple.to_string(), sha);
    }
    asset_entries.push(serde_json::json!({
        "name": "xidl-http-docs-x86_64-unknown-linux-musl.sha256"
    }));
    asset_entries.push(serde_json::json!({
        "name": "xidl-typescript-rest-adapters-riscv64gc-unknown-linux-gnu.sha256"
    }));

    routes.insert(
        format!("/api/repos/xidl/xidl-community/releases/tags/{tag}"),
        serde_json::json!({ "assets": asset_entries })
            .to_string()
            .into_bytes(),
    );
    // Second release where host sidecar exists only at `<archive>.sha256` to test fallback.
    routes.insert(
        format!("/web/xidl/xidl-community/releases/download/v0.4.0/{host_archive}"),
        host_bytes,
    );
    routes.insert(
        format!("/web/xidl/xidl-community/releases/download/v0.4.0/{host_archive}.sha256"),
        format!("{host_digest}  {host_archive}\n").into_bytes(),
    );
    routes.insert(
        "/api/repos/xidl/xidl-community/releases/tags/v0.4.0".to_string(),
        serde_json::json!({
            "assets": [{ "name": format!("{host_archive}.sha256") }]
        })
        .to_string()
        .into_bytes(),
    );
    routes.insert(
        "/api/repos/xidl/xidl-community/releases/tags/v-empty-assets".to_string(),
        b"{}".to_vec(),
    );
    routes.insert(
        "/api/repos/xidl/xidl-community/releases/tags/v-bad-json".to_string(),
        b"not-valid-json".to_vec(),
    );

    let server = MockGithubServer::start(routes);
    let temp = tempfile::tempdir().expect("temp dir");
    let source = GithubPluginSource::with_endpoints(server.web_url(), server.api_url());
    let cache = PluginCache::with_root(temp.path().to_path_buf(), Box::new(source));

    let entry = cache
        .resolve_lock_entry("typescript-rest-adapters", &exact(bin, "0.3.0"), None)
        .expect("resolve over mock github http")
        .expect("remote plugin entry");
    assert_eq!(entry.tag(), tag);
    assert_eq!(entry.checksums(), &expected);
    assert_eq!(
        fs::read_dir(temp.path()).expect("read cache root").count(),
        0
    );

    let requests = server.requests();
    let release_api_path = format!("/api/repos/xidl/xidl-community/releases/tags/{tag}");
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == release_api_path)
            .count(),
        1
    );
    let archive_requests: Vec<&String> = requests
        .iter()
        .filter(|path| path.ends_with(".tar.gz") || path.ends_with(".zip"))
        .collect();
    let expected_archive_path =
        format!("/web/xidl/xidl-community/releases/download/{tag}/{host_archive}");
    assert_eq!(archive_requests, vec![&expected_archive_path]);
    assert!(
        !requests
            .iter()
            .any(|path| path.contains("xidl-http-docs") || path.contains("riscv64gc")),
        "{requests:?}"
    );

    let fallback_entry = cache
        .resolve_lock_entry("typescript-rest-adapters", &exact(bin, "0.4.0"), None)
        .expect("resolve fallback archive sidecar")
        .expect("fallback entry");
    assert_eq!(
        fallback_entry.checksum_for(host_triple),
        Some(host_digest.as_str())
    );

    let direct = GithubPluginSource::with_endpoints(server.web_url(), server.api_url());
    let repo = PluginRepo::community();
    assert!(
        direct
            .release_assets(&repo, "v-empty-assets")
            .expect("missing assets key defaults empty")
            .is_empty()
    );

    let missing_err = direct
        .release_assets(&repo, "v9.9.9")
        .expect_err("404 release must fail");
    let (missing_name, missing_reason) = plugin_err(missing_err);
    assert_eq!(missing_name, repo.slug());
    assert!(
        missing_reason.contains("cannot list release assets for `v9.9.9`")
            && missing_reason.contains("cannot list releases")
            && missing_reason.contains("404"),
        "{missing_reason}"
    );
    assert!(
        server
            .requests()
            .iter()
            .any(|path| path == "/api/repos/xidl/xidl-community/releases/tags/v9.9.9")
    );

    let parse_err = direct
        .release_assets(&repo, "v-bad-json")
        .expect_err("invalid release JSON must fail");
    let (parse_name, parse_reason) = plugin_err(parse_err);
    assert_eq!(parse_name, repo.slug());
    assert!(
        parse_reason.contains("cannot list release assets for `v-bad-json`")
            && parse_reason.contains("cannot read the release listing"),
        "{parse_reason}"
    );

    let missing_asset_err = direct
        .fetch_asset_text(&repo, tag, "missing.sha256")
        .expect_err("404 sidecar must fail");
    let (asset_name, asset_reason) = plugin_err(missing_asset_err);
    assert_eq!(asset_name, repo.slug());
    assert!(
        asset_reason.contains("cannot download")
            && asset_reason.contains("missing.sha256")
            && asset_reason.contains("404"),
        "{asset_reason}"
    );
}
