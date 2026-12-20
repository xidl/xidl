"""Validate each generated schema and compare model decoders on original JSON bytes."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from behave import then, when
from jsonschema import Draft202012Validator
from referencing import Registry, Resource


ROOT = Path.cwd()
DATA = ROOT / "bdd/features/data"
FIXTURE = "json_schema_conformance"


def generate(source, target, output):
    compiler = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/xidlc"
    subprocess.run(
        [compiler, "gen", "-o", output, target, source], check=True, timeout=60
    )


@when("I generate JSON Schema documents for the contract fixtures")
def generate_fixture_schemas(context):
    context.temp_dir = tempfile.mkdtemp()
    fixtures = [
        *sorted((ROOT / "xidlc/tests/openapi").glob("*.idl")),
        *sorted(DATA.glob("versioned_*.idl")),
        *sorted(DATA.glob("versioned_libraries/*/xidl.toml")),
        DATA / "borrowed_responses.idl",
        DATA / "stream_versions.idl",
        DATA / "version_diff.idl",
        DATA / "version_map_declarations.idl",
        DATA / "relay_messaging/relay_messaging.idl",
        DATA / "integer_complements/api.idl",
        DATA / "integer_constants/api.idl",
    ]
    context.schema_outputs = {}
    for index, fixture in enumerate(fixtures):
        output = Path(context.temp_dir) / str(index)
        generate(fixture, "json-schema", output)
        files = sorted(output.glob("*.schema.json"))
        assert files, f"no schemas generated for {fixture}"
        context.schema_outputs[fixture] = files


def check_schemas(files):
    resources = {}
    for path in files:
        document = json.loads(path.read_bytes())
        assert document["$schema"] == "https://json-schema.org/draft/2020-12/schema", (
            path
        )
        Draft202012Validator.check_schema(document)
        resources[path.as_uri()] = Resource.from_contents(document)

    # Resolve each compilation in isolation, including sibling units and recursive refs.
    registry = Registry().with_resources(resources.items())
    for uri, resource in resources.items():
        resolver = registry.resolver(uri)
        pending = [resource]
        while pending:
            schema = pending.pop()
            if isinstance(schema.contents, dict) and "$ref" in schema.contents:
                resolver.lookup(schema.contents["$ref"])
            pending.extend(schema.subresources())
    return registry


@then("every document matches Draft 2020-12 and resolves its references locally")
def validate_fixture_schemas(context):
    for fixture, files in context.schema_outputs.items():
        try:
            check_schemas(files)
        except Exception as error:
            raise AssertionError(f"invalid schema for {fixture}") from error


@when("I generate a JSON Schema and Rust and TypeScript models for Probe")
def generate_probe(context):
    context.temp_dir = tempfile.mkdtemp()
    directory = Path(context.temp_dir)
    source = DATA / f"{FIXTURE}.idl"
    boilerplate = ROOT / "bdd/boilerplate" / FIXTURE
    generate(source, "json-schema", directory)

    rust = directory / "rust"
    ts = directory / "ts"
    shutil.copytree(boilerplate / "rust", rust)
    shutil.copytree(boilerplate / "ts", ts)
    for manifest, placeholder, dependency in [
        (rust / "Cargo.toml", "{{RUST_XIDL_RUST_PATH}}", "crates/xidl-rust"),
        (
            ts / "package.json",
            "{{TS_XIDL_TYPESCRIPT_CODEC_PATH}}",
            "typescript/xidl-typescript-codec",
        ),
    ]:
        manifest.write_text(
            manifest.read_text().replace(placeholder, (ROOT / dependency).as_posix())
        )
    generate(source, "rust", rust / "src")
    generate(source, "typescript", ts)
    subprocess.run(
        ["npm", "install", "--ignore-scripts"], cwd=ts, check=True, timeout=120
    )
    subprocess.run(
        ["node", "node_modules/typescript/bin/tsc", "--noEmit"],
        cwd=ts,
        check=True,
        timeout=120,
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


@then("the schema, Rust and Zod accept only the valid Probe samples")
def compare_probe(context):
    directory = Path(context.temp_dir)
    schema = directory / f"{FIXTURE}.schema.json"
    registry = check_schemas([schema])
    validator = Draft202012Validator(
        {"$ref": f"{schema.as_uri()}#/$defs/Probe"}, registry=registry
    )
    expected = {}
    for group in ("valid", "invalid"):
        files = sorted((DATA / FIXTURE / "samples" / group).glob("*.json"))
        assert files, f"no {group} samples"
        expected.update((path, group == "valid") for path in files)

    # Check JSON syntax here. Each model reads the file directly so 1.0 and
    # integers outside JavaScript's exact range reach its native parser intact.
    schema_results = {
        path: validator.is_valid(json.loads(path.read_bytes())) for path in expected
    }
    rust = decode_samples(
        directory / "rust",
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
    zod = decode_samples(
        directory / "ts", ["node", "--import", "tsx", "decode.ts"], expected
    )
    for path, valid in expected.items():
        assert schema_results[path] == rust[path] == zod[path] == valid, (
            f"{path}: expected={valid}, schema={schema_results[path]}, "
            f"rust={rust[path]}, zod={zod[path]}"
        )
