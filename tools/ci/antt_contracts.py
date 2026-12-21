"""Shared inventory, proof and mutation checks for AnTT projects."""
import importlib.util
import json
from pathlib import Path
import re
import shutil
import tempfile


def inventory(project, claims):
    config = json.loads((project / "antt-project.json").read_text())
    if config.get("axioms") or config.get("native-extensions") != ["nat"]:
        raise ValueError("unexpected AnTT trust settings")
    src = project / "src"
    modules = re.findall(r"^pub mod (\w+)$", (src / "Lib.antt").read_text(), re.M)
    if modules != list(claims):
        raise ValueError(f"unexpected modules in {project.name}")
    for module, names in claims.items():
        text = (src / f"{module}.antt").read_text()
        for claim in names:
            if not re.search(rf"^pub {claim}\s*:", text, re.M):
                raise ValueError(f"missing {module}.{claim}")


def verify(project, check, claims, mutations):
    baseline = check(project)
    print(baseline.stdout, end="")
    baseline.check_returncode()
    for module in claims:
        if not re.search(rf"^src/{module}\.antt: [1-9]\d* declaration\(s\) admitted, "
                         r"0 rejected, 0 with holes$", baseline.stdout, re.M):
            raise ValueError(f"incomplete proof check for {module}")
    for module, old, new, theorem in mutations:
        with tempfile.TemporaryDirectory() as tmp:
            copy = shutil.copytree(project, Path(tmp) / project.name)
            path = copy / "src" / f"{module}.antt"
            text = path.read_text()
            if text.count(old) != 1:
                raise ValueError(f"ambiguous mutation for {theorem}")
            path.write_text(text.replace(old, new))
            result = check(copy)
        expected = rf"^src/{module}\.antt:\d+:\d+: (TypeMismatch|NoProofFound): in `{theorem}`:"
        if result.returncode != 1 or not re.search(expected, result.stdout, re.M):
            raise ValueError(f"expected semantic rejection of {theorem}\n{result.stdout}")
        print(f"Mutation caught by {module}.{theorem}")


def checker():
    # Reuse the repository's image digest, read-only mount and isolated runner.
    spec = importlib.util.spec_from_file_location("stability", Path(__file__).with_name("stability-contracts.py"))
    stability = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(stability)
    return stability.check
