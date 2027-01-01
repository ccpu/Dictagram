"""Build a portable copy using locked Rust sources and local TinyASR archives."""
import argparse
import gzip
import hashlib
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "dist" / "personal"
BASE = ["silero_vad.onnx", "tinylid.bin", "tinypar.tpar"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("models", type=Path, help="TinyASR models directory containing .gz files")
    parser.add_argument("packs", nargs="*", default=["en-ru-uk", "en-fa"], help="Language packs without .tzf.gz")
    args = parser.parse_args()
    checksums = {name: digest for digest, name in (
        line.split() for line in (ROOT / "assets/models.sha256").read_text().splitlines()
    )}
    names = BASE + [f"{pack}.tzf" for pack in args.packs]
    for name in names:
        if name not in checksums:
            parser.error(f"Unknown language pack {name}")

    subprocess.run(["cargo", "build", "--release", "--locked", "--offline"], cwd=ROOT, check=True)
    models = OUTPUT / "models"
    models.mkdir(parents=True, exist_ok=True)
    for name in names:
        with gzip.open(args.models / (name + ".gz"), "rb") as archive:
            data = archive.read(64 * 1024 * 1024 + 1)
        if hashlib.sha256(data).hexdigest() != checksums[name]:
            raise ValueError(f"Unverified model {name}")
        dest = models / name
        if dest.exists():
            if hashlib.sha256(dest.read_bytes()).hexdigest() != checksums[name]:
                raise ValueError(f"Unexpected existing model, check {dest}")
        else:
            with dest.open("xb") as output:
                output.write(data)

    for source, name in [
        ("assets/portable.txt", "portable.txt"),
        ("LICENSE", "LICENSE.txt"),
        ("engine/LICENSE", "LICENSE-APACHE.txt"),
        ("assets/telegram/NOTICE.txt", "NOTICE.txt"),
        ("target/release/dictagram-cli.exe", "dictagram-cli.exe"),
        ("target/release/Dictagram.exe", "Dictagram.exe"),
    ]:
        shutil.copyfile(ROOT / source, OUTPUT / name)
    print(OUTPUT / "Dictagram.exe")


if __name__ == "__main__":
    main()
