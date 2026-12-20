"""Exercise declared field, tag and remaining-key rules on the same wire examples."""

import json
import os
from pathlib import Path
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
