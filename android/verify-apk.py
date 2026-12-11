"""Check the assembled APK's package, native libraries, and page alignment."""

import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile


def inspect(tool, *arguments):
    return subprocess.check_output([tool, *map(str, arguments)], text=True)


def main():
    apk, aapt, readelf = map(Path, sys.argv[1:])
    badging = inspect(aapt, "dump", "badging", apk)
    for requirement in (
        "name='io.github.thierry.shogirust'",
        "sdkVersion:'24'",
        "targetSdkVersion:'35'",
        "launchable-activity: name='org.shogirust.app.ShogiActivity'",
    ):
        if requirement not in badging:
            raise ValueError(f"Missing APK metadata: {requirement}")

    with ZipFile(apk) as archive, TemporaryDirectory() as temp:
        if "classes.dex" not in archive.namelist():
            raise ValueError("APK is missing the Android image-picker activity")
        for abi in ("arm64-v8a", "armeabi-v7a"):
            name = f"lib/{abi}/libshogi_app.so"
            library = Path(temp, f"{abi}.so")
            library.write_bytes(archive.read(name))
            symbols = inspect(readelf, "--dyn-syms", "--wide", library)
            for symbol in (
                "ANativeActivity_onCreate",
                "Java_org_shogirust_app_ShogiActivity_backRequested",
                "Java_org_shogirust_app_ShogiActivity_backdropSelected",
            ):
                if not any(line.rstrip().endswith(" " + symbol) and " UND " not in line
                           for line in symbols.splitlines()):
                    raise ValueError(f"{abi}: missing native symbol {symbol}")
            if abi == "arm64-v8a":
                segments = inspect(readelf, "--program-headers", "--wide", library)
                alignment = [int(line.split()[-1], 16) for line in segments.splitlines()
                             if line.strip().startswith("LOAD ")]
                if not alignment or min(alignment) < 16384:
                    raise ValueError("ARM64 APK requires 16 KiB-aligned ELF load segments")

    print("Package, loader symbols, picker bridge, ARM ABIs, and ARM64 alignment verified")


if __name__ == "__main__":
    main()
