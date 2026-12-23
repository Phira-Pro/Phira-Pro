"""Package the independently installable Percy hold plugin."""
import argparse
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent.parent


def package(destination):
    source = ROOT / "docs/plugins/examples/percy-hold"
    destination.mkdir(parents=True, exist_ok=True)
    output = destination / "Phira-Pro-Percy-Hold-v1.0.1.zip"
    with ZipFile(output, "w", ZIP_DEFLATED) as archive:
        for name in ("manifest.json", "main.rhai"):
            archive.write(source / name, name)
    with ZipFile(output) as archive:
        if archive.testzip() is not None:
            raise ValueError("Invalid plugin archive")
    print(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "dist/plugins")
    package(parser.parse_args().output)
