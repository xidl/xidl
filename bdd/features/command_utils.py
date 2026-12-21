"""Shared subprocess runner for BDD step modules."""

import subprocess


def run(command, *, cwd, timeout=600):
    result = subprocess.run(
        command, cwd=cwd, capture_output=True, text=True, timeout=timeout
    )
    assert result.returncode == 0, (
        f"command {command!r} failed with exit code {result.returncode}\n"
        f"{result.stdout}{result.stderr}"
    )
    return result
