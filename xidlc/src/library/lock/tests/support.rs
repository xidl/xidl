use super::super::*;
use crate::library::LibraryError;
use crate::library::discovery::LoadedManifest;
use crate::library::manifest::{Dependency, PluginRepo};
use crate::library::package::PackageFetcher;
use crate::library::plugin::{PluginArchive, PluginDownload, PluginSource};
use crate::library::source::PackageSource;
use crate::library::tests::plugin::support::digest as sha256_hex;
use crate::library::toolchain::target_triple;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

pub(super) const PAYLOAD: &str = "locked-plugin-binary\n";
pub(super) const COMMIT_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const COMMIT_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub(super) const COMMIT_C: &str = "cccccccccccccccccccccccccccccccccccccccc";

pub(super) type ArchiveMap = BTreeMap<(String, String), (Vec<u8>, String)>;
pub(super) type FetchRecord = (String, String, String);

pub(super) struct FakeDepState {
    pub(super) commits: Mutex<BTreeMap<(String, String), String>>,
    pub(super) fetches: Mutex<Vec<String>>,
}

pub(super) struct FakeLockFetcher(pub(super) Arc<FakeDepState>);

impl FakeLockFetcher {
    pub(super) fn new(entries: &[(&str, &str, &str)]) -> (Self, Arc<FakeDepState>) {
        let mut commits = BTreeMap::new();
        for (name, rev, commit) in entries {
            commits.insert(
                ((*name).to_string(), (*rev).to_string()),
                (*commit).to_string(),
            );
        }
        let state = Arc::new(FakeDepState {
            commits: Mutex::new(commits),
            fetches: Mutex::new(Vec::new()),
        });
        (Self(Arc::clone(&state)), state)
    }
}

impl PackageFetcher for FakeLockFetcher {
    fn fetch(
        &self,
        name: &str,
        dependency: &Dependency,
        destination: &Path,
    ) -> Result<(), LibraryError> {
        let Some((src, revision)) = dependency.git() else {
            return Err(LibraryError::Source {
                name: name.to_string(),
                src: "<path>".to_string(),
                reason: "expected git dependency".to_string(),
            });
        };
        {
            self.0
                .fetches
                .lock()
                .expect("fetch log")
                .push(format!("{name}@{}", revision.as_str()));
        }
        let commit = if LockedDependency::is_valid_commit(revision.as_str()) {
            revision.as_str().to_string()
        } else {
            let commits = self.0.commits.lock().expect("commits");
            commits
                .get(&(name.to_string(), revision.as_str().to_string()))
                .cloned()
                .ok_or_else(|| LibraryError::Fetch {
                    name: name.to_string(),
                    src: src.to_string(),
                    reason: format!("no fake commit for {name}@{}", revision.as_str()),
                })?
        };
        fs::create_dir_all(destination).map_err(|source| LibraryError::io(destination, source))?;
        let source = PackageSource::parse(name, src)?;
        let root = match source.subdir() {
            Some(subdir) => destination.join(subdir),
            None => destination.to_path_buf(),
        };
        fs::create_dir_all(&root).map_err(|source| LibraryError::io(&root, source))?;
        fs::write(destination.join(".xidl-revision"), revision.as_str())
            .map_err(|source| LibraryError::io(destination, source))?;
        fs::write(destination.join(".xidl-commit"), &commit)
            .map_err(|source| LibraryError::io(destination, source))?;
        fs::write(root.join("lib.idl"), format!("// {commit}\n"))
            .map_err(|source| LibraryError::io(&root, source))?;
        Ok(())
    }

    fn is_current(&self, dependency: &Dependency, destination: &Path) -> bool {
        let Some((_, revision)) = dependency.git() else {
            return false;
        };
        fs::read_to_string(destination.join(".xidl-revision"))
            .is_ok_and(|current| current.trim() == revision.as_str())
    }
}

pub(super) struct FakePluginState {
    pub(super) tags: Mutex<Vec<String>>,
    pub(super) archives: Mutex<ArchiveMap>,
    pub(super) tag_calls: Mutex<Vec<String>>,
    pub(super) fetches: Mutex<Vec<FetchRecord>>,
}

impl FakePluginState {
    pub(super) fn register_archive(&self, tag: &str, bin: &str, body: &str) -> String {
        let (bytes, sha) = Self::pack_archive(bin, body);
        let archive = Self::archive_name(bin);
        {
            self.archives
                .lock()
                .expect("archives")
                .insert((tag.to_string(), archive), (bytes, sha.clone()));
        }
        sha
    }

    fn archive_name(bin: &str) -> String {
        let triple = target_triple().expect("supported test platform");
        let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
        format!("{bin}-{triple}.{ext}")
    }

    fn pack_archive(bin: &str, body: &str) -> (Vec<u8>, String) {
        let dir = tempfile::tempdir().expect("pack temp dir");
        fs::write(dir.path().join(bin), body).expect("write binary");
        let archive_path = dir.path().join(if cfg!(windows) {
            "plugin.zip"
        } else {
            "plugin.tar.gz"
        });
        let mut cmd = Command::new("tar");
        if cfg!(windows) {
            cmd.args(["-a", "-cf"]);
        } else {
            cmd.env("COPYFILE_DISABLE", "1").args(["-czf"]);
        }
        let status = cmd
            .arg(&archive_path)
            .arg("-C")
            .arg(dir.path())
            .arg(bin)
            .status()
            .expect("run tar");
        assert!(status.success(), "tar failed");
        let bytes = fs::read(&archive_path).expect("read archive");
        let sha = sha256_hex(&bytes);
        (bytes, sha)
    }
}

pub(super) struct FakeLockPluginSource(pub(super) Arc<FakePluginState>);

impl FakeLockPluginSource {
    pub(super) fn new(tags: &[&str]) -> (Self, Arc<FakePluginState>) {
        let state = Arc::new(FakePluginState {
            tags: Mutex::new(tags.iter().map(|tag| (*tag).to_string()).collect()),
            archives: Mutex::new(BTreeMap::new()),
            tag_calls: Mutex::new(Vec::new()),
            fetches: Mutex::new(Vec::new()),
        });
        (Self(Arc::clone(&state)), state)
    }
}

impl PluginSource for FakeLockPluginSource {
    fn release_tags(&self, repo: &PluginRepo) -> Result<Vec<String>, LibraryError> {
        {
            self.0
                .tag_calls
                .lock()
                .expect("tag calls")
                .push(repo.canonical());
        }
        Ok(self.0.tags.lock().expect("tags").clone())
    }

    fn fetch(&self, request: &PluginDownload) -> Result<PluginArchive, LibraryError> {
        {
            self.0.fetches.lock().expect("fetch calls").push((
                request.repo().canonical(),
                request.tag().to_string(),
                request.archive().to_string(),
            ));
        }
        let key = (request.tag().to_string(), request.archive().to_string());
        let (bytes, checksum) = {
            let archives = self.0.archives.lock().expect("archives");
            archives.get(&key).cloned()
        }
        .ok_or_else(|| {
            LibraryError::plugin(
                request.plugin(),
                format!("missing fake archive for {} {}", key.0, key.1),
            )
        })?;
        Ok(PluginArchive::new(bytes, checksum))
    }
}

pub(super) struct LockFixture;

impl LockFixture {
    pub(super) fn write_manifest(dir: &Path, toml_text: &str) -> LoadedManifest {
        fs::create_dir_all(dir).expect("manifest dir");
        fs::write(dir.join("api.idl"), "struct Demo { int32 id; };\n").expect("write idl");
        fs::write(dir.join("xidl.toml"), toml_text).expect("write manifest");
        LoadedManifest::discover(dir)
            .expect("discover manifest")
            .expect("manifest exists")
    }
}
