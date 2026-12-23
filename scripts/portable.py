"""Build the optional method-93 ZIP on Python 3.14+ and verify every entry."""
import argparse
import zipfile
from pathlib import Path


def build(folder: Path, archive: Path) -> None:
    files = ["BatteryHub.exe", "LICENSE", "README.md", "icons/128x128.png",
             "USBPcap-source.zip", "USBPcap-NOTICE.txt"]
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_ZSTANDARD, compresslevel=22) as out:
        for name in files:
            out.write(folder / name, name)
    with zipfile.ZipFile(archive) as check:
        if check.namelist() != files or any(
            check.read(name) != (folder / name).read_bytes() for name in files
        ):
            raise ValueError("Portable ZIP roundtrip failed")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    cli.add_argument("archive", type=Path)
    args = cli.parse_args()
    build(args.folder, args.archive)
