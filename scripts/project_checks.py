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


STAGES: list[tuple[str, Callable[[], int | None]]] = [
    ("No Password In .env", no_password_in_env),
]
STAGE_GROUPS: dict[str, str] = {}
STAGE_INPUTS: dict[str, list[str]] = {}
TYPE_TARGETS: list[Path] = []
TYPST_HANDWRITTEN_EXTRA: list[Path] = []
