"""Reuse a verified, relocatable ARM SVN runtime without inheriting host OS requirements."""
from macos_sqlite import privatize_sqlite, reject_system_sqlite

import argparse
import hashlib
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tarfile
import tempfile
import time
import sys

URL = "https://github.com/firzen/StoneSVN/releases/download/v1.6.0/StoneSVN_aarch64.app.tar.gz"
SHA256 = "8d6c9e8e5c46a970b84d4ffa4e335d0a840db804a73d331b7a3edd5433d1a82c"
PREFIX = "StoneSVN.app/Contents/Resources/svn-runtime/"
MAX_ARCHIVE = 64 * 1024 * 1024
MAX_CONTENT = 256 * 1024 * 1024


def verify_archive(archive, expected=SHA256):
    if archive.stat().st_size > MAX_ARCHIVE:
        raise ValueError("Runtime archive exceeds size limit")
    digest = hashlib.sha256()
    with archive.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    if digest.hexdigest() != expected:
        raise ValueError("Runtime archive SHA256 mismatch")


def download_archive(archive, expected=SHA256):
    # Retry only into a fresh temporary file; no failed response can be staged.
    for attempt in range(3):
        try:
            subprocess.run([
                "curl", "--disable", "--fail", "--location", "--proto", "=https",
                "--proto-redir", "=https", "--connect-timeout", "20", "--max-time", "180",
                "--max-filesize", str(MAX_ARCHIVE), "--silent", "--show-error",
                "--output", str(archive), URL,
            ], check=True, timeout=200, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            verify_archive(archive, expected)
            return
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            archive.unlink(missing_ok=True)
            if attempt == 2:
                raise
            print(f"Runtime download attempt {attempt + 1}/3 failed ({type(error).__name__}); retrying", file=sys.stderr)
            time.sleep(2 ** attempt)


def extract_runtime(archive, destination):
    destination.mkdir()
    names = set()
    total = 0
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            if not member.name.startswith(PREFIX):
                continue
            relative = member.name[len(PREFIX):]
            parts = PurePosixPath(relative).parts
            if not relative:
                continue
            if relative.startswith("/") or ".." in parts or "\\" in relative or ":" in relative:
                raise ValueError("Unsafe runtime archive path")
            target = destination.joinpath(*parts)
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            if not member.isfile() or not parts or relative in names:
                raise ValueError("Runtime archive contains links, special or duplicate files")
            names.add(relative)
            total += member.size
            if total > MAX_CONTENT or len(names) > 1000:
                raise ValueError("Runtime archive content exceeds limit")
            target.parent.mkdir(parents=True, exist_ok=True)
            with source.extractfile(member) as content, target.open("xb") as output:
                shutil.copyfileobj(content, output)
            target.chmod(0o755 if member.mode & 0o111 else 0o644)
    if not all((destination / name).is_file() for name in ("svn", "svn-bin")):
        raise ValueError("Missing SVN runtime executables")
    if not (destination / "licenses").is_dir() or not any((destination / "licenses").iterdir()):
        raise ValueError("Missing SVN runtime licenses")


def deployment_versions(load_commands):
    versions = []
    for block in re.split(r"Load command \d+", load_commands):
        if re.search(r"\bcmd LC_BUILD_VERSION\b", block):
            match = re.search(r"\bminos ([0-9.]+)", block)
        elif re.search(r"\bcmd LC_VERSION_MIN_MACOSX\b", block):
            match = re.search(r"\bversion ([0-9.]+)", block)
        else:
            continue
        if match:
            versions.append(tuple(map(int, match.group(1).split("."))))
    if not versions:
        raise ValueError("Missing Mach-O deployment target")
    return versions


def check_deployment(load_commands, maximum=(15, 0, 0)):
    for version in deployment_versions(load_commands):
        if (version + (0, 0, 0))[:3] > maximum:
            raise ValueError("Mach-O minimum macOS exceeds 15.0")


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def verify_binary(binary):
    if run("lipo", "-archs", str(binary)).split() != ["arm64"]:
        raise ValueError(f"Expected ARM64 binary: {binary.name}")
    check_deployment(run("otool", "-l", str(binary)))
    run("codesign", "--verify", "--strict", str(binary))


def verify_runtime(root):
    binaries = [root / "svn-bin", *root.glob("*.dylib")]
    if len(binaries) < 2:
        raise ValueError("Missing SVN runtime dependencies")
    for binary in binaries:
        verify_binary(binary)
        for line in run("otool", "-L", str(binary)).splitlines()[1:]:
            name = line.strip().split(" (compatibility version ", 1)[0]
            reject_system_sqlite(name)
            if name.startswith(("/usr/lib/", "/System/Library/")):
                continue
            if not name.startswith("@loader_path/"):
                raise ValueError(f"Non-relocatable SVN dependency: {name}")
            relative = name[len("@loader_path/"):]
            if PurePosixPath(relative).parts != (relative,) or not (root / relative).is_file():
                raise ValueError(f"Missing or unsafe SVN dependency: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--archive", type=Path, help="Use an already downloaded pinned archive")
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument("--app-binary", type=Path)
    args = parser.parse_args()
    if args.verify_only:
        verify_runtime(args.destination)
        if args.app_binary:
            verify_binary(args.app_binary)
        return
    if args.destination.exists():
        raise ValueError("Runtime output already exists")
    args.destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="stonesvn-pinned-svn-", dir=args.destination.parent) as temp:
        temp = Path(temp)
        archive = temp / "app.tar.gz"
        cached = args.archive or os.environ.get("STONESVN_PINNED_SVN_ARCHIVE")
        if cached:
            # Snapshot before verification so a shared cache cannot change during extraction.
            with Path(cached).open("rb") as source, archive.open("xb") as output:
                size = 0
                while chunk := source.read(1024 * 1024):
                    size += len(chunk)
                    if size > MAX_ARCHIVE:
                        raise ValueError("Runtime archive exceeds size limit")
                    output.write(chunk)
        else:
            download_archive(archive)
        verify_archive(archive)
        staged = temp / "runtime"
        extract_runtime(archive, staged)
        privatize_sqlite(staged)
        verify_runtime(staged)
        os.replace(staged, args.destination)
    print("Verified v1.6.0 ARM SVN runtime: SHA256, licenses, ARM64, relative dependencies, macOS <= 15.0")


if __name__ == "__main__":
    main()
