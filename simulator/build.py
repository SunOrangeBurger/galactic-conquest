#!/usr/bin/env python3
"""Builds the installer that students get.

    python3 simulator/build.py            makes simulator/wheels/galactic_sim-*.whl
    python3 simulator/build.py --bundle   only copies in the parts from other folders

Needs Rust, and maturin (`pip install maturin`). A wheel only works on the kind
of computer it was built on; .github/workflows/simulator.yml builds all of them.
"""
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
BUNDLED = HERE / "python" / "galactic_sim" / "bundled"
# The opponents and the match viewer belong to other folders of the repository.
PARTS = [
    "starter-bot/starter_bot", "starter-bot/personalities", "starter-bot/settings.toml",
    "test-bots/client.py", "test-bots/rule_bot.py", "test-bots/random_bot.py",
    "dashboard/index.html", "dashboard/style.css", "dashboard/js", "dashboard/fonts",
]


def bundle():
    shutil.rmtree(BUNDLED, ignore_errors=True)
    for part in PARTS:
        source, target = HERE.parent / part, BUNDLED / part
        if not source.exists():
            print(f"warning: leaving out {part}, which isn't in the repository")
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        if source.is_dir():
            shutil.copytree(source, target, ignore=shutil.ignore_patterns("__pycache__"))
        else:
            shutil.copy(source, target)


if __name__ == "__main__":
    bundle()
    if "--bundle" not in sys.argv:
        subprocess.run([sys.executable, "-m", "maturin", "build", "--release", "--locked",
                        "--out", "wheels"], cwd=HERE, check=True)
