use super::{TestResult, run_xidlc};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn format_idl(cwd: &Path, file: &str) -> TestResult<String> {
    let output = run_xidlc(cwd, &["fmt", file])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn fmt_check_verifies_idl_and_rust_files_without_modifying_them() -> TestResult<()> {
    let dir = TempDir::new()?;
    let unformatted_idl = "struct Item{string name;long id;};\n";
    fs::write(dir.path().join("raw.idl"), unformatted_idl)?;
    let formatted_idl = format_idl(dir.path(), "raw.idl")?;
    assert_ne!(formatted_idl, unformatted_idl);
    assert!(formatted_idl.contains("struct Item"), "{formatted_idl}");
    assert!(formatted_idl.contains("string name;"), "{formatted_idl}");
    assert!(formatted_idl.contains("long id;"), "{formatted_idl}");
    assert!(formatted_idl.ends_with('\n'));

    fs::write(dir.path().join("clean.idl"), &formatted_idl)?;
    fs::write(dir.path().join("dirty1.idl"), unformatted_idl)?;
    fs::write(dir.path().join("dirty2.idl"), "struct Other{long x;};\n")?;

    let clean_out = run_xidlc(dir.path(), &["fmt", "--check", "clean.idl"])?;
    assert_eq!(clean_out.status.code(), Some(0));
    assert!(clean_out.stdout.is_empty());
    assert!(clean_out.stderr.is_empty());
    assert_eq!(
        fs::read_to_string(dir.path().join("clean.idl"))?,
        formatted_idl
    );

    let mixed_out = run_xidlc(
        dir.path(),
        &["fmt", "--check", "clean.idl", "dirty1.idl", "dirty2.idl"],
    )?;
    assert_eq!(mixed_out.status.code(), Some(1));
    assert!(mixed_out.stdout.is_empty());
    let stderr = String::from_utf8(mixed_out.stderr)?;
    assert_eq!(
        stderr.lines().collect::<Vec<_>>(),
        vec!["Would reformat dirty1.idl", "Would reformat dirty2.idl"]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("dirty1.idl"))?,
        unformatted_idl
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("dirty2.idl"))?,
        "struct Other{long x;};\n"
    );

    let unformatted_rs = "fn   main( ) { let   x = 1 ; }\n";
    let formatted_rs = xidlc::fmt::format_rust_source(unformatted_rs)?;
    assert_eq!(formatted_rs, "fn main() {\n    let x = 1;\n}\n");
    fs::write(dir.path().join("clean.rs"), &formatted_rs)?;
    fs::write(dir.path().join("dirty.rs"), unformatted_rs)?;

    let rs_ok = run_xidlc(
        dir.path(),
        &["fmt", "--check", "--lang", "rust", "clean.rs"],
    )?;
    assert_eq!(rs_ok.status.code(), Some(0));
    assert!(rs_ok.stdout.is_empty());
    assert!(rs_ok.stderr.is_empty());

    let rs_dirty = run_xidlc(
        dir.path(),
        &["fmt", "--check", "--lang", "rust", "dirty.rs"],
    )?;
    assert_eq!(rs_dirty.status.code(), Some(1));
    assert!(rs_dirty.stdout.is_empty());
    assert_eq!(
        String::from_utf8(rs_dirty.stderr)?
            .lines()
            .collect::<Vec<_>>(),
        vec!["Would reformat dirty.rs"]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("dirty.rs"))?,
        unformatted_rs
    );

    let conflict = run_xidlc(dir.path(), &["fmt", "--check", "--inplace", "dirty1.idl"])?;
    assert_eq!(conflict.status.code(), Some(2));
    assert!(conflict.stdout.is_empty());
    let conflict_stderr = String::from_utf8(conflict.stderr)?;
    assert!(
        conflict_stderr.contains("--check") && conflict_stderr.contains("--inplace"),
        "{conflict_stderr}"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("dirty1.idl"))?,
        unformatted_idl
    );

    let inplace = run_xidlc(dir.path(), &["fmt", "--inplace", "dirty1.idl"])?;
    assert!(inplace.status.success());
    assert_eq!(
        fs::read_to_string(dir.path().join("dirty1.idl"))?,
        formatted_idl
    );
    Ok(())
}

#[test]
fn fmt_check_and_inplace_fail_without_corrupting_invalid_or_missing_files() -> TestResult<()> {
    let dir = TempDir::new()?;
    let broken_idl = "struct Broken {";
    let broken_rs = "fn main( {";
    fs::write(dir.path().join("broken.idl"), broken_idl)?;
    fs::write(dir.path().join("broken.rs"), broken_rs)?;

    let bad_idl = run_xidlc(dir.path(), &["fmt", "--check", "broken.idl"])?;
    assert_eq!(bad_idl.status.code(), Some(1));
    assert!(bad_idl.stdout.is_empty());
    let bad_idl_stderr = String::from_utf8(bad_idl.stderr)?;
    assert!(
        !bad_idl_stderr.contains("Would reformat"),
        "{bad_idl_stderr}"
    );
    assert!(
        bad_idl_stderr.contains("broken.idl") && bad_idl_stderr.contains("Parse source error"),
        "{bad_idl_stderr}"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("broken.idl"))?,
        broken_idl
    );

    let bad_inplace = run_xidlc(dir.path(), &["fmt", "--inplace", "broken.idl"])?;
    assert_eq!(bad_inplace.status.code(), Some(1));
    assert!(bad_inplace.stdout.is_empty());
    let bad_inplace_stderr = String::from_utf8(bad_inplace.stderr)?;
    assert!(
        !bad_inplace_stderr.contains("Would reformat"),
        "{bad_inplace_stderr}"
    );
    assert!(
        bad_inplace_stderr.contains("broken.idl")
            && bad_inplace_stderr.contains("Parse source error"),
        "{bad_inplace_stderr}"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("broken.idl"))?,
        broken_idl
    );

    let bad_rs = run_xidlc(
        dir.path(),
        &["fmt", "--check", "--lang", "rust", "broken.rs"],
    )?;
    assert_eq!(bad_rs.status.code(), Some(1));
    assert!(bad_rs.stdout.is_empty());
    let bad_rs_stderr = String::from_utf8(bad_rs.stderr)?;
    assert!(!bad_rs_stderr.contains("Would reformat"), "{bad_rs_stderr}");
    assert!(
        bad_rs_stderr.contains("invalid rust source"),
        "{bad_rs_stderr}"
    );
    assert_eq!(fs::read_to_string(dir.path().join("broken.rs"))?, broken_rs);

    let missing = run_xidlc(dir.path(), &["fmt", "--check", "missing.idl"])?;
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    let missing_stderr = String::from_utf8(missing.stderr)?;
    let missing_lower = missing_stderr.to_ascii_lowercase();
    assert!(
        !missing_stderr.contains("Would reformat"),
        "{missing_stderr}"
    );
    assert!(
        missing_stderr.contains("idlc:")
            && (missing_lower.contains("no such file")
                || missing_lower.contains("not found")
                || missing_lower.contains("cannot find")),
        "{missing_stderr}"
    );
    Ok(())
}
