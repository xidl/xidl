"""Exercise declared field, tag and remaining-key rules on the same wire examples."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from behave import then, when
from jsonschema import Draft202012Validator
from referencing import Registry
from referencing.jsonschema import DRAFT202012

ROOT = Path.cwd()
DATA = ROOT / "bdd/features/data"
SHAPES = DATA / "wire_shapes"


def generation_command(source, target, output):
    compiler = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/xidlc"
    return [compiler, "gen", "-o", output, target, source]


def generate(source, target, output):
    subprocess.run(generation_command(source, target, output), check=True, timeout=60)


def sample_verdicts(directory):
    expected = {}
    for group in ("valid", "invalid"):
        files = sorted((directory / group).glob("*.json"))
        assert files, f"no {group} samples"
        expected.update((path, group == "valid") for path in files)

    return expected


def check_examples(directory, unit, examples):
    registry = Registry()
    for path in directory.glob("openapi_*.json"):
        document = json.loads(path.read_bytes())
        for component in document["components"]["schemas"].values():
            Draft202012Validator.check_schema(component)
        registry = registry.with_resource(
            path.as_uri(), DRAFT202012.create_resource(document)
        )
    document = (directory / f"openapi_{unit}.json").as_uri()
    for name, value, valid in examples:
        ref = f"{document}#/components/schemas/{name}"
        validator = Draft202012Validator({"$ref": ref}, registry=registry)
        assert validator.is_valid(value) == valid, f"{ref}: {value}, expected={valid}"


@when("I generate OpenAPI for the tagged union")
def generate_tagged_probe(context):
    context.temp_dir = tempfile.mkdtemp()
    generate(SHAPES / "probe.idl", "openapi", context.temp_dir)


@then("OpenAPI accepts only the valid tagged samples")
def compare_tagged_probe(context):
    expected = sample_verdicts(SHAPES / "samples")
    cases = [
        ("Probe", json.loads(path.read_bytes()), valid)
        for path, valid in expected.items()
    ]
    check_examples(Path(context.temp_dir), "probe", cases)


@then("OpenAPI rejects a case field that shadows the tag")
def reject_shadowed_tag(context):
    output = Path(context.temp_dir) / "collision"
    result = subprocess.run(
        generation_command(SHAPES / "collision.idl", "openapi", output),
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert result.returncode != 0, "OpenAPI accepted a tag collision"
    assert "'kind' that collides with @discriminator" in result.stderr, result.stderr
    assert not any(output.iterdir()), "OpenAPI emitted files for an invalid union"


@when("I generate OpenAPI for flattened imports")
def generate_imports(context):
    context.temp_dir = tempfile.mkdtemp()
    generate(DATA / "flattened_imports/item.idl", "openapi", context.temp_dir)


@then("OpenAPI applies imported field and extra key rules at the enclosing object")
def compare_imports(context):
    item = {"count": 1, "id/part~x": 2, "revision": 3, "source/label~x": "id"}
    order = {"count": 1, "id": "x"}
    check_examples(
        Path(context.temp_dir),
        "item",
        [
            ("Product", {"count": 1, "color": "blue"}, True),
            ("Product", {"count": 1, "color": 2}, False),
            ("Item", {**item, "color": "blue"}, True),
            ("Item", {**item, "color": 2}, False),
            ("Item", {**item, "id/part~x": "wrong"}, False),
            ("Item", {**item, "note": "longer"}, False),
            ("Item", {**item, "source/label~x": "longer"}, False),
            ("Item", {"count": 1, "id/part~x": 2, "source/label~x": "id"}, False),
            ("Order", {**order, "nested": {"id": "y"}, "free": True}, True),
            ("Order", {**order, "nested": {"id": "y", "free": True}}, False),
            ("Order", {**order, "id": 2}, False),
            ("Order", {**order, "code": "longer"}, False),
            ("Order", {"count": 1}, False),
            ("RevisedOrder", order, False),
            ("RevisedOrder", {**order, "revision": 2}, True),
            ("RevisedOrder", {**order, "revision": 2, "free": True}, False),
            ("Event", {"kind": "1", "id": "x"}, True),
            ("Event", {"kind": "1", "id": "x", "free": True}, False),
            ("Event", {"kind": "1"}, False),
            (
                "Event",
                {
                    "kind": "2",
                    "id/part~x": 2,
                    "revision": 3,
                    "source/label~x": "id",
                    "color": "blue",
                },
                True,
            ),
            ("Event", {"kind": "3", "code": "ok", "free": True}, True),
            ("Event", {"kind": "3", "code": "longer"}, False),
            ("Event", {"kind": "4", "extra": 4}, True),
            ("Event", {"kind": "4", "extra": "wrong"}, False),
        ],
    )


def decode_samples(directory, command, samples):
    result = subprocess.run(
        [*command, *samples],
        cwd=directory,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
        timeout=180,
    )
    outcomes = {}
    for line in result.stdout.splitlines():
        verdict, path = line.split(" ", 1)
        assert verdict in {"accept", "reject"} and Path(path) not in outcomes, line
        outcomes[Path(path)] = verdict == "accept"
    assert outcomes.keys() == set(samples), (
        f"unexpected decoder output: {result.stdout}"
    )
    return outcomes


def prepare_probe(directory, language):
    manifest, placeholder, dependency = {
        "rust": ("Cargo.toml", "{{RUST_XIDL_RUST_PATH}}", "crates/xidl-rust"),
        "ts": (
            "package.json",
            "{{TS_XIDL_TYPESCRIPT_CODEC_PATH}}",
            "typescript/xidl-typescript-codec",
        ),
        "go": ("go.mod", "{{GOLANG_XIDL_GO_CODEC_PATH}}", "golang/xidl-go-codec"),
    }[language]
    package = directory / language
    shutil.copytree(ROOT / "bdd/boilerplate/wire_shapes" / language, package)
    path = package / manifest
    path.write_text(
        path.read_text().replace(placeholder, (ROOT / dependency).as_posix())
    )
    return package


@when("I generate Rust models for the tagged union")
def generate_tagged_rust(context):
    context.temp_dir = tempfile.mkdtemp()
    package = prepare_probe(Path(context.temp_dir), "rust")
    source = SHAPES / "probe.idl"
    generate(source, "rust", package / "src")


@then("Rust applies the tagged field and integer rules")
def compare_tagged_rust(context):
    expected = sample_verdicts(SHAPES / "samples")
    verdicts = decode_samples(
        Path(context.temp_dir) / "rust",
        [
            "cargo",
            "run",
            "--quiet",
            "--target-dir",
            ROOT / "bdd/.temp/rust_target",
            "--",
        ],
        expected,
    )
    assert verdicts == expected, f"Rust verdicts: {verdicts}"


@when("I generate TypeScript models for the tagged union")
def generate_tagged_ts(context):
    context.temp_dir = tempfile.mkdtemp()
    package = prepare_probe(Path(context.temp_dir), "ts")
    source = SHAPES / "probe.idl"
    generate(source, "typescript", package)
    subprocess.run(
        ["npm", "install", "--ignore-scripts"], cwd=package, check=True, timeout=120
    )
    subprocess.run(
        ["node", "node_modules/typescript/bin/tsc", "--noEmit"],
        cwd=package,
        check=True,
        timeout=120,
    )


@then("TypeScript applies the tagged field and integer rules")
def compare_tagged_ts(context):
    expected = sample_verdicts(SHAPES / "samples")
    # JSON.parse rounds uint64::MAX to 2**64. The adjacent representable value remains valid.
    expected[SHAPES / "samples/valid/extremes.json"] = False
    verdicts = decode_samples(
        Path(context.temp_dir) / "ts",
        ["node", "--import", "tsx", "decode.ts"],
        expected,
    )
    assert verdicts == expected, f"TypeScript verdicts: {verdicts}"


@when("I generate Go models for the tagged union")
def generate_tagged_go(context):
    context.temp_dir = tempfile.mkdtemp()
    package = prepare_probe(Path(context.temp_dir), "go")
    source = SHAPES / "probe.idl"
    for target in ("go", "go-rest"):
        generate(source, target, package / target)


@then("Go applies the tagged field and integer rules")
def compare_tagged_go(context):
    expected = sample_verdicts(SHAPES / "samples")
    verdicts = decode_samples(
        Path(context.temp_dir) / "go", ["go", "run", "."], expected
    )
    assert verdicts == expected, f"Go verdicts: {verdicts}"
