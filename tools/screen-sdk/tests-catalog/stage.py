"""Build the private catalog test pair without editing or launching the desktop app."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
SLOT = "renderGuideLineup={guideHeader.lineup}"
PROBE = """renderGuideLineup={lease => lease.surface === 0
          ? catalogProbe(guideHeader.lineup(lease), channelCatalog, command => CatalogPilot.send(command))
          : guideHeader.lineup(lease)}"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for bundle.js and Plugin.js")
    parser.add_argument("--mixed", type=Path, default=HERE.parents[2] / "mixed")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output already exists")
    for key in ("NSH_CLI", "NSH_TSC"):
        if not Path(os.environ.get(key, "")).is_file():
            parser.error(f"set {key} to the pinned tool")
    cli = Path(os.environ["NSH_CLI"]).resolve()
    tsc = Path(os.environ["NSH_TSC"]).resolve()
    with tempfile.TemporaryDirectory(prefix="catalog-") as folder:
        stage = Path(folder)
        for pattern in ("*.ts", "*.tsx", "tsconfig.json"):
            for source in args.mixed.glob(pattern):
                shutil.copyfile(source, stage / source.name)
        for name in ("Plugin.tsx", "CatalogProbe.tsx"):
            shutil.copyfile(HERE / name, stage / name)
        entry = stage / "Lab.tsx"
        source = entry.read_text(encoding="utf-8")
        if source.count(SLOT) != 1:
            parser.error("expected exactly one Guide lineup in mixed/Lab.tsx")
        entry.write_text('import { catalogProbe } from "./CatalogProbe";\n' +
                         source.replace(SLOT, PROBE), encoding="utf-8")
        subprocess.run([cli, "check", "Lab.tsx", "--tsc", tsc], cwd=stage, check=True)
        subprocess.run([cli, "build", "--split", "Lab.tsx", "-o", "dist"], cwd=stage, check=True)
        pair = [stage / "dist" / name for name in ("bundle.js", "Plugin.js")]
        if not all(file.stat().st_size for file in pair):
            parser.error("empty catalog fixture output")
        args.output.mkdir(parents=True)
        for file in pair:
            shutil.copyfile(file, args.output / file.name)


if __name__ == "__main__":
    main()
