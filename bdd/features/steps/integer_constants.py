"""Execute constants from independently generated Rust compilation units."""

import os
from pathlib import Path
import shutil
import subprocess

from behave import then, when

from command_utils import run


@when("I generate the split integer constant Rust library")
def generate_constants(context):
    root = Path.cwd()
    cli = root / "target/debug/xidlc"
    source = Path(context.idl_file)
    output = Path(context.lang_dir)
    run(
        [
            str(cli),
            "lint",
            "--deny",
            "warnings",
            *map(str, source.parent.glob("*.idl")),
        ],
        cwd=root,
    )
    command = [str(cli), "gen", "--out-dir", str(output), "rust", str(source)]
    run(command, cwd=root)
    first = {path.name: path.read_bytes() for path in output.glob("*.rs")}
    assert set(first) == {"api.rs", "core.rs"}, first.keys()
    run(command, cwd=root)
    assert first == {path.name: path.read_bytes() for path in output.glob("*.rs")}


@then("the compiled constant library preserves masks and imported values")
def execute_constants(context):
    root = Path.cwd()
    output = Path(context.lang_dir)
    boilerplate = root / "bdd/boilerplate/integer_constants"
    for name in ("Cargo.toml", "main.rs"):
        shutil.copy(boilerplate / name, output / name)
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(root / "bdd/.temp/rust_target")
    # The generated units have only serde dependencies, already used by this suite.
    result = subprocess.run(
        ["cargo", "run", "--quiet", "--offline"],
        cwd=output,
        env=env,
        capture_output=True,
        text=True,
        timeout=300,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert result.stdout.strip() == "PASS: integer constants"


@when('I generate the integer expression "{declaration}"')
def generate_invalid_integer(context, declaration):
    root = Path.cwd()
    output = Path(context.lang_dir)
    source_dir = output / "source"
    source_dir.mkdir()
    for name in ("core.idl", "xidl.toml"):
        shutil.copy(Path(context.idl_file).with_name(name), source_dir)
    source = source_dir / "api.idl"
    source.write_text('import "core.idl";\n' + declaration)
    cli = root / "target/debug/xidlc"
    run([str(cli), "lint", "--deny", "warnings", str(source)], cwd=root)
    manifest = source_dir / "xidl.toml"
    for target in ("rust", "go"):
        run(
            [str(cli), "gen", "--out-dir", str(output / target), target, str(manifest)],
            cwd=root,
        )


@then("Rust and Go reject the generated integer contract")
def reject_invalid_integer(context):
    output = Path(context.lang_dir)
    rust_source = output / "rust/api.rs"
    go_source = output / "go/api/api.go"
    env = os.environ.copy()
    env.update(GOPROXY="off", GOSUMDB="off", GOTOOLCHAIN="local", GOWORK="off")

    def reject(command):
        result = subprocess.run(
            command, cwd=output, env=env, capture_output=True, text=True, timeout=120
        )
        assert result.returncode != 0, command
        return result.stderr

    rust = reject(
        [
            os.environ.get("RUSTC", "rustc"),
            "--edition=2024",
            "--crate-type=lib",
            str(rust_source),
            "-o",
            str(output / "invalid.rlib"),
        ]
    )
    assert "error[E0080]" in rust and "api.rs:" in rust, rust
    go = reject(["go", "test", str(go_source)])
    assert "api.go:" in go and ("overflows" in go or "division by zero" in go), go
