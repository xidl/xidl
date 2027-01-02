use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ServerEndpoints {
    pub(crate) http: String,
    pub(crate) tcp: String,
    pub(crate) ipc: String,
}

pub(crate) struct ToolchainEnv {
    pub(crate) go_bin: Option<PathBuf>,
    pub(crate) node_bin: Option<PathBuf>,
    pub(crate) tsc_bin: Option<PathBuf>,
}

impl ToolchainEnv {
    pub(crate) fn discover() -> Self {
        let go_bin = Self::probe_in_path("go", "version");
        let node_bin = Self::probe_in_path("node", "--version");
        let tsc_bin = Self::probe_in_path("tsc", "--version").or_else(Self::probe_workspace_tsc);
        Self {
            go_bin,
            node_bin,
            tsc_bin,
        }
    }

    fn probe_in_path(bin: &str, flag: &str) -> Option<PathBuf> {
        Command::new(bin)
            .arg(flag)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .filter(|status| status.success())
            .map(|_| PathBuf::from(bin))
    }

    fn probe_workspace_tsc() -> Option<PathBuf> {
        let candidate = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()?
            .join("typescript/xidl-typescript-client/node_modules/.bin/tsc");
        if !candidate.is_file() {
            return None;
        }
        Command::new(&candidate)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .filter(|status| status.success())
            .map(|_| candidate)
    }
}

pub(crate) struct LiveServerDaemon {
    child: Child,
    pub(crate) endpoints: ServerEndpoints,
}

impl LiveServerDaemon {
    pub(crate) fn spawn(cmd: &mut Command, label: &str) -> Self {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn {label}: {e}"));
        let stdout = child.stdout.take().expect("daemon stdout");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let bytes = reader.read_line(&mut line).expect("read READY banner");
        assert!(bytes > 0, "{label} exited before printing READY banner");
        let payload = line.trim().strip_prefix("READY ").expect("READY prefix");
        let endpoints: ServerEndpoints = serde_json::from_str(payload).expect("valid READY JSON");
        std::thread::spawn(move || {
            let mut sink = String::new();
            while reader.read_line(&mut sink).unwrap_or(0) > 0 {
                sink.clear();
            }
        });
        Self { child, endpoints }
    }

    pub(crate) fn shutdown(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

impl Drop for LiveServerDaemon {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
