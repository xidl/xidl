from pathlib import Path

from behave import then

from command_utils import run


@then("the generated TypeScript numeric bound validators enforce declared limits")
def numeric_bound_validators(context):
    output = Path(context.lang_dir)
    script = Path("bdd/boilerplate/numeric_bounds/ts/verify.ts").read_text()
    (output / "verify.ts").write_text(script)
    tsx = (
        Path.cwd() / "typescript/xidl-typescript-codec/node_modules/.bin/tsx"
    ).resolve()
    result = run([str(tsx), "verify.ts"], cwd=output)
    assert "PASS: numeric bounds" in result.stdout
