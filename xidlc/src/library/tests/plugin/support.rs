//! Shared fixtures for plugin cache tests.

use super::super::support::write;
use crate::library::discovery::LoadedManifest;
use crate::library::plugin::PluginRequest;
use crate::library::toolchain::target_triple;
use crate::library::{LibraryError, Manifest, PluginCache, PluginPin, PluginRepo, PluginSpec};
use semver::{Version, VersionReq};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub(super) const PAYLOAD: &str = "plugin-bytes\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RecordedDownload {
    pub(super) repo: PluginRepo,
    pub(super) tag: String,
    pub(super) archive: String,
    pub(super) plugin: String,
}

pub(super) struct FakeState {
    tags: Vec<String>,
    archive: Vec<u8>,
    checksum: String,
    tag_repos: Mutex<Vec<PluginRepo>>,
    fetches: Mutex<Vec<RecordedDownload>>,
}

pub(super) struct FakeSource(Arc<FakeState>);

impl crate::library::PluginSource for FakeSource {
    fn release_tags(&self, repo: &PluginRepo) -> Result<Vec<String>, LibraryError> {
        self.0.tag_repos.lock().expect("tag log").push(repo.clone());
        Ok(self.0.tags.clone())
    }

    fn fetch(
        &self,
        request: &crate::library::PluginDownload,
    ) -> Result<crate::library::PluginArchive, LibraryError> {
        self.0
            .fetches
            .lock()
            .expect("fetch log")
            .push(RecordedDownload {
                repo: request.repo().clone(),
                tag: request.tag().to_string(),
                archive: request.archive().to_string(),
                plugin: request.plugin().to_string(),
            });
        Ok(crate::library::PluginArchive::new(
            self.0.archive.clone(),
            self.0.checksum.clone(),
        ))
    }
}

pub(super) struct Harness {
    _temp: tempfile::TempDir,
    pub(super) root: PathBuf,
    state: Arc<FakeState>,
    pub(super) cache: PluginCache,
}

impl Harness {
    pub(super) fn new(_name: &str, tags: &[&str], archive: Vec<u8>, checksum: &str) -> Self {
        let temp = tempfile::tempdir().expect("plugin harness dir");
        let root = temp.path().to_path_buf();
        let state = Arc::new(FakeState {
            tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
            archive,
            checksum: checksum.to_string(),
            tag_repos: Mutex::new(Vec::new()),
            fetches: Mutex::new(Vec::new()),
        });
        let cache = PluginCache::with_root(root.clone(), Box::new(FakeSource(Arc::clone(&state))));
        Self {
            _temp: temp,
            root,
            state,
            cache,
        }
    }

    pub(super) fn tag_repos(&self) -> Vec<PluginRepo> {
        self.state.tag_repos.lock().expect("tag log").clone()
    }

    pub(super) fn fetches(&self) -> Vec<RecordedDownload> {
        self.state.fetches.lock().expect("fetch log").clone()
    }

    pub(super) fn ensure(&self, key: &str, spec: &PluginSpec) -> Result<PathBuf, LibraryError> {
        self.cache
            .ensure(&PluginRequest::new(key, &self.root, spec))
    }
}

pub(super) fn plugin_err(error: LibraryError) -> (String, String) {
    match error {
        LibraryError::Plugin { name, reason } => (name, reason),
        other => panic!("expected LibraryError::Plugin, got {other:?}"),
    }
}

pub(super) fn pack(bin: &str) -> Vec<u8> {
    pack_entry(None, bin)
}

pub(super) fn pack_nested(subdir: &str, bin: &str) -> Vec<u8> {
    pack_entry(Some(subdir), bin)
}

fn pack_entry(subdir: Option<&str>, bin: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("plugin pack dir");
    let entry = match subdir {
        Some(subdir) => Path::new(subdir).join(bin),
        None => PathBuf::from(bin),
    };
    write(&dir.path().join(&entry), PAYLOAD);
    let archive_name = if cfg!(windows) {
        "plugin.zip"
    } else {
        "plugin.tar.gz"
    };
    let archive = dir.path().join(archive_name);
    let mut command = Command::new("tar");
    if cfg!(windows) {
        command.args(["-a", "-cf"]);
    } else {
        command.env("COPYFILE_DISABLE", "1").args(["-czf"]);
    }
    let root_entry = subdir
        .and_then(|value| value.split('/').next())
        .unwrap_or(bin);
    let status = command
        .arg(&archive)
        .arg("-C")
        .arg(dir.path())
        .arg(root_entry)
        .status()
        .expect("create plugin archive");
    assert!(status.success(), "tar failed to pack {bin}");
    fs::read(&archive).expect("read packed archive")
}

/// Independent FIPS 180-4 SHA-256 so tests never self-verify via `Checksum`.
pub(in crate::library) fn digest(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&((bytes.len() as u64) * 8).to_be_bytes());
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let word: [u8; 4] = chunk[i * 4..i * 4 + 4].try_into().expect("4-byte word");
            w[i] = u32::from_be_bytes(word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

pub(super) fn archive_name(bin: &str) -> String {
    let triple = target_triple().expect("supported platform");
    let extension = if cfg!(windows) { "zip" } else { "tar.gz" };
    format!("{bin}-{triple}.{extension}")
}

pub(super) fn cached(root: &Path, repo: &PluginRepo, tag: &str, bin: &str) -> PathBuf {
    let exe = if cfg!(windows) {
        format!("{bin}.exe")
    } else {
        bin.to_string()
    };
    root.join(repo.host())
        .join(repo.owner())
        .join(repo.repo())
        .join(tag)
        .join(exe)
}

pub(super) fn community(bin: &str, pin: PluginPin) -> PluginSpec {
    PluginSpec::Community {
        bin: bin.to_string(),
        pin,
    }
}

pub(super) fn exact(bin: &str, version: &str) -> PluginSpec {
    community(
        bin,
        PluginPin::Exact(Version::parse(version).expect("version")),
    )
}

pub(super) fn requirement(bin: &str, requirement: &str) -> PluginSpec {
    community(
        bin,
        PluginPin::Requirement(VersionReq::parse(requirement).expect("requirement")),
    )
}

pub(super) fn only_plugin(entry: &str) -> PluginSpec {
    let text = format!("name = \"billing\"\nversion = \"1.0.0\"\n\n[plugins]\n{entry}\n");
    let manifest = Manifest::parse(Path::new("xidl.toml"), &text).expect("parse plugin");
    manifest
        .plugins()
        .values()
        .next()
        .expect("plugin entry")
        .clone()
}

pub(super) fn load_manifest(dir: &Path, plugins: &str) -> LoadedManifest {
    write(
        &dir.join("xidl.toml"),
        &format!("name = \"billing\"\nversion = \"1.0.0\"\n\n[plugins]\n{plugins}\n"),
    );
    LoadedManifest::discover(&dir.join("xidl.toml"))
        .expect("read manifest")
        .expect("xidl.toml")
}

#[cfg(unix)]
pub(super) fn assert_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path).expect("metadata").permissions().mode();
    assert_eq!(mode & 0o777, 0o755, "{}", path.display());
}
