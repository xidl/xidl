//! Generation fixtures for contracts that import other IDL units.

use std::{collections::BTreeMap, fs, io, path::Path};
use xidlc::driver::{ArgsGenerate, Driver};

/// Generate the importing API and read every source, including nested packages.
pub(super) fn render_import(root: &Path, target: &str) -> BTreeMap<String, String> {
    let output = root.join(target);
    let manifest = root.join("xidl.toml");
    fs::write(
        &manifest,
        r#"name = "import_fixture"
version = "1.0.0"
files = ["api.idl"]
"#,
    )
    .expect("write import fixture manifest");
    Driver::run(ArgsGenerate {
        lang: target.into(),
        out_dir: output.to_string_lossy().into_owned(),
        files: vec![manifest],
        client: true,
        server: true,
        dry_run: false,
        mock: false,
        api_version: None,
        api_versions: None,
        target_props: Default::default(),
    })
    .unwrap_or_else(|err| panic!("{target}: failed to generate the importing API: {err}"));

    let mut rendered = BTreeMap::new();
    read_sources(&output, &output, &mut rendered)
        .unwrap_or_else(|err| panic!("{target}: failed to read generated files: {err}"));
    rendered
}

fn read_sources(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<String, String>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            read_sources(root, &path, files)?;
        } else {
            let relative = path
                .strip_prefix(root)
                .expect("generated path under output");
            files.insert(
                relative.to_string_lossy().into_owned(),
                fs::read_to_string(&path)?,
            );
        }
    }
    Ok(())
}
