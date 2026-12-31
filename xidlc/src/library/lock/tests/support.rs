use super::super::*;
use crate::library::LibraryError;
use crate::library::discovery::LoadedManifest;
use crate::library::manifest::{Dependency, PluginRepo};
use crate::library::package::PackageFetcher;
use crate::library::plugin::{PluginArchive, PluginDownload, PluginSource};
use crate::library::source::PackageSource;
use crate::library::tests::plugin::support::digest as sha256_hex;
use crate::library::toolchain::{KNOWN_TARGET_TRIPLES, target_triple};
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
pub(super) type AssetListCall = (String, String);
pub(super) type AssetTextCall = (String, String, String);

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
    pub(super) release_assets: Mutex<BTreeMap<String, Vec<String>>>,
    pub(super) text_assets: Mutex<BTreeMap<(String, String), String>>,
    pub(super) asset_list_error: Mutex<Option<String>>,
    pub(super) tag_calls: Mutex<Vec<String>>,
    pub(super) fetches: Mutex<Vec<FetchRecord>>,
    pub(super) asset_list_calls: Mutex<Vec<AssetListCall>>,
    pub(super) asset_text_calls: Mutex<Vec<AssetTextCall>>,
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

    pub(super) fn register_asset_name(&self, tag: &str, asset: &str) {
        let mut assets = self.release_assets.lock().expect("release assets");
        let list = assets.entry(tag.to_string()).or_default();
        if !list.iter().any(|existing| existing == asset) {
            list.push(asset.to_string());
        }
    }

    pub(super) fn register_sidecar_asset(&self, tag: &str, asset: &str, body: &str) {
        self.register_asset_name(tag, asset);
        {
            self.text_assets
                .lock()
                .expect("text assets")
                .insert((tag.to_string(), asset.to_string()), body.to_string());
        }
    }

    pub(super) fn register_all_target_checksums(
        &self,
        tag: &str,
        bin: &str,
        body: &str,
    ) -> BTreeMap<String, String> {
        let host_triple = target_triple().expect("supported test platform");
        let host_sha = self.register_archive(tag, bin, body);
        let mut expected = BTreeMap::new();
        for &triple in KNOWN_TARGET_TRIPLES {
            let archive = Self::archive_name_for(bin, triple);
            let sidecar_asset = format!("{bin}-{triple}.sha256");
            self.register_asset_name(tag, &archive);
            let sha = if triple == host_triple {
                host_sha.clone()
            } else {
                sha256_hex(format!("{body}-{triple}").as_bytes())
            };
            let prefix = if triple.contains("windows") { "*" } else { " " };
            let sidecar_body = format!("{sha} {prefix}{archive}\n");
            self.register_sidecar_asset(tag, &sidecar_asset, &sidecar_body);
            expected.insert(triple.to_string(), sha);
        }
        expected
    }

    pub(super) fn archive_name_for(bin: &str, triple: &str) -> String {
        let ext = if triple.contains("windows") {
            "zip"
        } else {
            "tar.gz"
        };
        format!("{bin}-{triple}.{ext}")
    }

    fn archive_name(bin: &str) -> String {
        let triple = target_triple().expect("supported test platform");
        Self::archive_name_for(bin, triple)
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
            release_assets: Mutex::new(BTreeMap::new()),
            text_assets: Mutex::new(BTreeMap::new()),
            asset_list_error: Mutex::new(None),
            tag_calls: Mutex::new(Vec::new()),
            fetches: Mutex::new(Vec::new()),
            asset_list_calls: Mutex::new(Vec::new()),
            asset_text_calls: Mutex::new(Vec::new()),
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

    fn release_assets(&self, repo: &PluginRepo, tag: &str) -> Result<Vec<String>, LibraryError> {
        {
            self.0
                .asset_list_calls
                .lock()
                .expect("asset list calls")
                .push((repo.canonical(), tag.to_string()));
        }
        let injected_error = self
            .0
            .asset_list_error
            .lock()
            .expect("asset list error")
            .clone();
        if let Some(reason) = injected_error {
            return Err(LibraryError::plugin(&repo.slug(), reason));
        }
        let assets = self
            .0
            .release_assets
            .lock()
            .expect("release assets")
            .get(tag)
            .cloned()
            .unwrap_or_default();
        Ok(assets)
    }

    fn fetch_asset_text(
        &self,
        repo: &PluginRepo,
        tag: &str,
        asset: &str,
    ) -> Result<String, LibraryError> {
        {
            self.0
                .asset_text_calls
                .lock()
                .expect("asset text calls")
                .push((repo.canonical(), tag.to_string(), asset.to_string()));
        }
        let key = (tag.to_string(), asset.to_string());
        let text = {
            let texts = self.0.text_assets.lock().expect("text assets");
            texts.get(&key).cloned()
        };
        text.ok_or_else(|| {
            LibraryError::plugin(
                &repo.slug(),
                format!("missing fake asset text for {} {}", key.0, key.1),
            )
        })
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
