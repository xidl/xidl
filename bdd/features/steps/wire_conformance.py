"""Compose existing Hurl reports, generated contracts and generated SDKs."""

import json
import os
from pathlib import Path
import subprocess
import tempfile

from behave import given, then
from jsonschema import Draft202012Validator
from referencing import Registry
from referencing.jsonschema import DRAFT202012
from generated_sdks import GeneratedSDKs
from openapi_responses import OpenAPIResponses


def generated_documents(context):
    root = Path.cwd()
    output = Path(context.temp_dir) / "openapi"
    cli = root / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/xidlc"
    subprocess.run(
        [str(cli), "gen", "-o", str(output), "openapi", *context.idl_files],
        check=True,
        timeout=120,
    )
    return {path.name: json.loads(path.read_text()) for path in output.glob("*.json")}


@then("every Hurl response matches its generated OpenAPI contract")
def openapi_responses(context):
    documents = [
        doc for doc in generated_documents(context).values() if doc.get("paths")
    ]
    assert len(documents) == 1, (
        "ordinary wire probe must have one generated HTTP contract"
    )
    for report in context.hurl_reports:
        responses = OpenAPIResponses(report)
        for call in responses.calls():
            responses.validate(call, documents[0])


@then('generated clients use the same "{fixture}" wire contract')
def generated_clients(context, fixture):
    assert Path(context.idl_file).stem == fixture
    GeneratedSDKs(fixture).run(context)


@given("a contract that flattens imported object types")
def imported_objects(context):
    context.temp_dir = tempfile.mkdtemp()
    root = Path(context.temp_dir)
    (root / "labels.idl").write_text(
        """typedef map<string, string> Tags;
        struct Tagged { int32 id; @flatten Tags tags; };
        @final struct Shape { string id; };"""
    )
    item = root / "item.idl"
    item.write_text(
        """import "labels.idl";
        struct Product { int32 count; @flatten labels::Tags extra; };
        struct Item { int32 count; @flatten labels::Tagged tag; };
        struct Order { int32 count; @flatten labels::Shape shape; };"""
    )
    context.idl_files = [item]


@then("the generated OpenAPI schemas classify these objects")
def check_imported_objects(context):
    base = "https://schemas.example/"
    registry = Registry().with_resources(
        (base + name, DRAFT202012.create_resource(doc))
        for name, doc in generated_documents(context).items()
    )
    for row in context.table:
        ref = base + "openapi_item.json#/components/schemas/" + row["schema"]
        validator = Draft202012Validator({"$ref": ref}, registry=registry)
        obj = json.loads(row["object"])
        if row["valid"] == "yes":
            validator.validate(obj)
        else:
            assert not validator.is_valid(obj), (ref, obj)
