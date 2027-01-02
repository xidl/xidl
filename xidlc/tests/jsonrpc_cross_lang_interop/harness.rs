use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::parity::CodegenBundle;
use crate::toolchain::{LiveServerDaemon, ToolchainEnv};

const GO_SERVER_HARNESS: &str = include_str!("go_server_harness.go.txt");
const GO_CLIENT_HARNESS: &str = include_str!("go_client_harness.go.txt");
const GO_STREAM_CHECKS: &str = include_str!("go_stream_checks.go.txt");
const GO_WIRE_CHECKS: &str = include_str!("go_wire_checks.go.txt");
const GO_PIPE_BRIDGE: &str = include_str!("go_pipe_bridge.go.txt");

const TS_NODE_SHIMS: &str = include_str!("ts_node_shims.d.ts.txt");
const TS_SERVER_HARNESS: &str = include_str!("ts_server_harness.ts.txt");
const TS_CLIENT_HARNESS: &str = include_str!("ts_client_harness.ts.txt");
const TS_STREAM_CHECKS: &str = include_str!("ts_stream_checks.ts.txt");
const TS_WIRE_CHECKS: &str = include_str!("ts_wire_checks.ts.txt");
const TS_PIPE_BRIDGE: &str = include_str!("ts_pipe_bridge.ts.txt");

const GO_RUNNER_MAIN: &str = r#"package main

import ("flag"; "fmt"; "interop"; "os")

func main() {
	mode, ipc := flag.String("mode", "", ""), flag.String("ipc", "", "")
	httpURL, tcp := flag.String("http", "", ""), flag.String("tcp", "", "")
	nodeBin, tsDir := flag.String("node", "", ""), flag.String("tsdir", "", "")
	flag.Parse()
	var err error
	switch *mode {
	case "serve":
		err = interop.RunServerDaemon(*ipc)
	case "serve-pipe":
		err = interop.RunPipeServerDaemon()
	case "client":
		err = interop.RunClientMatrix(*httpURL, *tcp, *ipc)
	case "client-pipe":
		err = interop.RunPipeClientMatrix(*nodeBin, *tsDir)
	default:
		err = fmt.Errorf("unknown --mode=%q", *mode)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
"#;

const GO_SMOKE_TEST: &str = r#"package interop

import "testing"

func TestGeneratedSurfaceCompiles(t *testing.T) {
	h := NewInteropHubHandler(NewReferenceHub())
	if !h.AcceptsMethod("interop.Hub.mutate_budget") || !h.AcceptsStream("interop.Hub.transform_tokens") {
		t.Fatal("unexpected method routing table")
	}
}
"#;

const TSCONFIG_JSON: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ES2022",
    "moduleResolution": "bundler",
    "lib": ["ES2022", "DOM"],
    "strict": true,
    "noImplicitAny": true,
    "noEmit": true,
    "allowImportingTsExtensions": true,
    "skipLibCheck": false
  },
  "include": ["./*.ts", "./*.d.ts"]
}
"#;

pub(crate) struct InteropWorkspace {
    _root_dir: TempDir,
    _sock_dir: TempDir,
    go_dir: PathBuf,
    ts_dir: PathBuf,
    sock_root: PathBuf,
}

impl InteropWorkspace {
    pub(crate) fn prepare(bundle: &CodegenBundle) -> Self {
        let root_dir = tempfile::tempdir().expect("create interop temp workspace");
        let sock_dir = Self::short_socket_tempdir();
        let go_dir = root_dir.path().join("go_interop");
        let ts_dir = root_dir.path().join("ts_interop");
        fs::create_dir_all(go_dir.join("cmd/runner")).expect("create go cmd dir");
        fs::create_dir_all(&ts_dir).expect("create ts dir");

        fs::write(go_dir.join("go.mod"), "module interop\n\ngo 1.22\n").expect("write go.mod");
        for (name, content) in &bundle.go_files {
            fs::write(go_dir.join(name), content).expect("write generated Go file");
        }
        for (name, src) in [
            ("server_harness.go", GO_SERVER_HARNESS),
            ("client_harness.go", GO_CLIENT_HARNESS),
            ("stream_checks.go", GO_STREAM_CHECKS),
            ("wire_checks.go", GO_WIRE_CHECKS),
            ("pipe_bridge.go", GO_PIPE_BRIDGE),
            ("smoke_test.go", GO_SMOKE_TEST),
            ("cmd/runner/main.go", GO_RUNNER_MAIN),
        ] {
            fs::write(go_dir.join(name), src).expect("write Go harness file");
        }

        for (name, src) in [
            ("package.json", "{\"type\":\"module\"}\n"),
            ("tsconfig.json", TSCONFIG_JSON),
            ("interop.ts", bundle.ts_source.as_str()),
            ("node_shims.d.ts", TS_NODE_SHIMS),
            ("server_harness.ts", TS_SERVER_HARNESS),
            ("client_harness.ts", TS_CLIENT_HARNESS),
            ("stream_checks.ts", TS_STREAM_CHECKS),
            ("wire_checks.ts", TS_WIRE_CHECKS),
            ("pipe_bridge.ts", TS_PIPE_BRIDGE),
        ] {
            fs::write(ts_dir.join(name), src).expect("write TS harness file");
        }

        let sock_root = sock_dir.path().to_path_buf();
        Self {
            _root_dir: root_dir,
            _sock_dir: sock_dir,
            go_dir,
            ts_dir,
            sock_root,
        }
    }

    pub(crate) fn verify_toolchains_and_live_roundtrips(&self) {
        let tools = ToolchainEnv::discover();

        if let Some(tsc) = &tools.tsc_bin {
            self.verify_typescript_strict_compile(tsc);
        } else {
            eprintln!("skipping `tsc --noEmit`: `tsc` binary not found in PATH");
        }

        let go_runner = if let Some(go_bin) = &tools.go_bin {
            Some(self.verify_and_build_go(go_bin))
        } else {
            eprintln!("skipping Go compilation check: `go` binary not found in PATH");
            None
        };

        let (Some(go_runner), Some(node_bin)) = (go_runner, tools.node_bin.as_deref()) else {
            eprintln!(
                "skipping live cross-language wire harness: requires both `go` and `node` in PATH"
            );
            return;
        };

        if TcpListener::bind("127.0.0.1:0").is_ok() {
            self.run_ts_client_against_go_server(&go_runner, node_bin);
            self.run_go_client_against_ts_server(&go_runner, node_bin);
        } else {
            eprintln!(
                "[interop] loopback socket bind blocked by OS sandbox; running live cross-process stdio pipe wire round-trips"
            );
            self.run_pipe_roundtrips(&go_runner, node_bin);
        }
    }

    fn short_socket_tempdir() -> TempDir {
        let tmp = Path::new("/tmp");
        if tmp.is_dir()
            && let Ok(dir) = tempfile::Builder::new().prefix("xrpc-").tempdir_in(tmp)
        {
            return dir;
        }
        tempfile::tempdir().expect("socket tempdir")
    }

    fn verify_typescript_strict_compile(&self, tsc: &Path) {
        let out = Command::new(tsc)
            .args(["--project", "tsconfig.json", "--pretty", "false"])
            .current_dir(&self.ts_dir)
            .output()
            .expect("invoke tsc --noEmit");
        assert!(
            out.status.success(),
            "strict `tsc --noEmit` failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn verify_and_build_go(&self, go_bin: &Path) -> PathBuf {
        if let Ok(gofmt) = Command::new("gofmt")
            .args(["-l", "interop.go", "interop_jsonrpc.go"])
            .current_dir(&self.go_dir)
            .output()
            && gofmt.status.success()
        {
            let diff = String::from_utf8_lossy(&gofmt.stdout);
            assert!(
                diff.trim().is_empty(),
                "generated Go artifacts are not gofmt-clean:\n{diff}"
            );
        }

        let go_cache = self.go_dir.join("gocache");
        for args in [
            &["vet", "./..."][..],
            &["test", "-v", "./..."],
            &["build", "-o", "go_runner", "./cmd/runner"],
        ] {
            let out = Command::new(go_bin)
                .args(args)
                .current_dir(&self.go_dir)
                .env("GOCACHE", &go_cache)
                .output()
                .expect("run go toolchain command");
            assert!(
                out.status.success(),
                "`go {}` failed:\nstdout:\n{}\nstderr:\n{}",
                args.join(" "),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        self.go_dir.join("go_runner")
    }

    fn run_pipe_roundtrips(&self, go_runner: &Path, node_bin: &Path) {
        let ts_to_go = Command::new(node_bin)
            .arg("--experimental-transform-types")
            .arg("client_harness.ts")
            .arg("--pipe")
            .arg(go_runner)
            .arg(&self.go_dir)
            .current_dir(&self.ts_dir)
            .output()
            .expect("spawn TS Client -> Go Server pipe interop");
        assert!(
            ts_to_go.status.success(),
            "TS Client -> Go Server live wire interop failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&ts_to_go.stdout),
            String::from_utf8_lossy(&ts_to_go.stderr)
        );

        let go_to_ts = Command::new(go_runner)
            .arg("--mode=client-pipe")
            .arg(format!("--node={}", node_bin.display()))
            .arg(format!("--tsdir={}", self.ts_dir.display()))
            .current_dir(&self.go_dir)
            .output()
            .expect("spawn Go Client -> TS Server pipe interop");
        assert!(
            go_to_ts.status.success(),
            "Go Client -> TS Server live wire interop failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&go_to_ts.stdout),
            String::from_utf8_lossy(&go_to_ts.stderr)
        );
    }

    fn run_ts_client_against_go_server(&self, go_runner: &Path, node_bin: &Path) {
        let sock_path = self.sock_root.join("go.sock");
        let mut daemon = LiveServerDaemon::spawn(
            Command::new(go_runner)
                .arg("--mode=serve")
                .arg(format!("--ipc={}", sock_path.display()))
                .current_dir(&self.go_dir),
            "Go JSON-RPC server",
        );
        let ep = &daemon.endpoints;
        let out = Command::new(node_bin)
            .args([
                "--experimental-transform-types",
                "client_harness.ts",
                &ep.http,
                &ep.tcp,
                &ep.ipc,
            ])
            .current_dir(&self.ts_dir)
            .output()
            .expect("spawn Node TS client harness");
        daemon.shutdown();
        assert!(
            out.status.success(),
            "TS Client -> Go Server live interop failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn run_go_client_against_ts_server(&self, go_runner: &Path, node_bin: &Path) {
        let sock_path = self.sock_root.join("ts.sock");
        let mut daemon = LiveServerDaemon::spawn(
            Command::new(node_bin)
                .arg("--experimental-transform-types")
                .arg("server_harness.ts")
                .arg(&sock_path)
                .current_dir(&self.ts_dir),
            "TypeScript JSON-RPC server",
        );
        let ep = &daemon.endpoints;
        let out = Command::new(go_runner)
            .args([
                "--mode=client",
                &format!("--http={}", ep.http),
                &format!("--tcp={}", ep.tcp),
                &format!("--ipc={}", ep.ipc),
            ])
            .current_dir(&self.go_dir)
            .output()
            .expect("spawn Go client harness");
        daemon.shutdown();
        assert!(
            out.status.success(),
            "Go Client -> TS Server live interop failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
