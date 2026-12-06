"""The project's own stages of the quality gate. Rendered once, never updated.

scripts/check.py is the template's and is overwritten by every template
update; this file is the project's and is never touched again after the
scaffold. Whatever the gate has to check that only this project knows -- a
vendored building block, a data catalogue, an import boundary -- goes here, so
check.py stays byte-identical to the template's and an update never has to
merge around it.

Names check.py reads, every one optional:

    STAGES                   (name, callable) pairs, run right after
                             "Docs Integrity"; a stage prints what is wrong and
                             calls sys.exit(1), or returns to pass. One named
                             "Docs Integrity" replaces the template's stage
    STAGE_GROUPS             {stage name: group}: the group a stage runs in,
                             default "project". Groups run at the same time
                             (python, rust, web, typst, repo, project); a stage
                             that reads what another writes joins its group
    STAGE_INPUTS             {stage name: [glob, ...]}: the files a stage reads,
                             its own code outside scripts/ included; while
                             none changed since it passed, it is skipped. No
                             entry, no skip. `**` spans directories
    TYPE_TARGETS             paths ty checks; empty means the default, src/
    TYPST_HANDWRITTEN_EXTRA  hand-written Typst outside main.typ, config.typ
                             and chapters/, for the "Typst Format Check"

`make_cmd_runner` in check.py wraps a subprocess into a stage the same way.
Both dicts may name a template stage too.
"""

import os
import shutil
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SECRET_KEYS = ("DAVBOARD_PASS",)


def no_password_in_env() -> None:
    """Refuse an app password in .env: it belongs in the system keyring.

    DAVBOARD_PASS exists as an environment override for the test server
    (src/davboard/testserver.py). In .env it would be a credential in a file
    every agent, snapshot and backup of this checkout can read.
    """
    env = ROOT / ".env"
    if not env.is_file():
        return
    for number, line in enumerate(env.read_text(encoding="utf-8").splitlines(), start=1):
        key, _, value = line.strip().removeprefix("export ").partition("=")
        if key.strip() in SECRET_KEYS and value.strip().strip("'\""):
            print(
                f"❌ .env:{number} sets {key.strip()}. The app password is never kept in a "
                "file: remove the line and sign in on the board, which keeps it in the keyring."
            )
            sys.exit(1)


def dependency_licences() -> None:
    """Refuse a crate whose licence deny.toml does not allow.

    The release binary carries every crate of the graph inside it, so a
    licence that asks for more than its notice would bind the binary
    (deny.toml says which are allowed, and why). cargo-deny reads Cargo.lock
    and the crates cargo has already fetched; it needs no network then.

    cargo-deny is a standalone binary. On the runner scripts/ci-setup.sh
    installs it, and a missing one fails there. On a machine without it the
    stage says so and passes: the commit is still judged on the runner, and a
    gate that is red for a tool nobody was told to install gets skipped whole.
    """
    tool = shutil.which("cargo-deny")
    if tool is None:
        if os.environ.get("CI"):  # noqa: TID251 the runner sets it, and only this stage asks
            print("❌ cargo-deny not on PATH -- scripts/ci-setup.sh installs it")
            sys.exit(1)
        print("cargo-deny not on PATH -- licences not checked here, CI checks them")
        print("  install: brew install cargo-deny")
        return
    result = subprocess.run([tool, "--locked", "check", "licenses"], cwd=ROOT, check=False)
    if result.returncode != 0:
        sys.exit(result.returncode)


STAGES: list[tuple[str, Callable[[], int | None]]] = [
    ("No Password In .env", no_password_in_env),
    ("Dependency Licences", dependency_licences),
]
STAGE_GROUPS: dict[str, str] = {}
# No entry for "Dependency Licences" without the tool: a stage that passed by
# saying it could not check must run again once it can.
STAGE_INPUTS: dict[str, list[str]] = (
    {"Dependency Licences": ["deny.toml", "Cargo.lock", "Cargo.toml", "crates/*/Cargo.toml"]}
    if shutil.which("cargo-deny") is not None
    else {}
)
TYPE_TARGETS: list[Path] = []
TYPST_HANDWRITTEN_EXTRA: list[Path] = []
