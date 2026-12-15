import json
from pathlib import Path

from behave import then


@then(
    "only the version with an implicit error response declares the default error schema"
)
def versioned_errors(context):
    output = Path(context.lang_dir)
    v1 = json.loads((output / "openapi_versioned_errors.v1.json").read_text())
    v2 = json.loads((output / "openapi_versioned_errors.v2.json").read_text())
    declared = v1["paths"]["/items/{id}"]["get"]["responses"]
    for status, name in [("400", "BadRequest"), ("500", "InternalError")]:
        schema = declared[status]["content"]["application/json"]["schema"]
        assert schema["$ref"] == f"#/components/schemas/v1.{name}"
    assert "Error" not in v1["components"]["schemas"]
    implicit = v2["paths"]["/items"]["get"]["responses"]["500"]
    schema = implicit["content"]["application/json"]["schema"]
    assert schema["$ref"] == "#/components/schemas/Error"
    assert "Error" in v2["components"]["schemas"]
