"""Make the SVN SQLite dependency private, including pinned legacy runtimes."""
from pathlib import Path
import shutil
import subprocess

SYSTEM_SQLITE = "/usr/lib/libsqlite3.dylib"


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def privatize_sqlite(root):
    prefix = Path(run("brew", "--prefix", "sqlite"))
    source = prefix / "lib/libsqlite3.0.dylib"
    target = root / source.name
    if run("lipo", "-archs", str(source)).split() != run("lipo", "-archs", str(root / "svn-bin")).split():
        raise ValueError("SQLite and SVN architectures differ")
    shutil.copyfile(source.resolve(strict=True), target)
    target.chmod(0o755)
    private = "@loader_path/" + target.name
    run("install_name_tool", "-id", private, str(target))
    for binary in [root / "svn-bin", *root.glob("*.dylib")]:
        dependencies = run("otool", "-L", str(binary)).splitlines()[1:]
        for line in dependencies:
            name = line.strip().split(" (compatibility version ", 1)[0]
            if name == SYSTEM_SQLITE or ("sqlite" in name and name.startswith("/")):
                run("install_name_tool", "-change", name, private, str(binary))
        run("codesign", "--force", "--sign", "-", str(binary))
    for binary in [root / "svn-bin", *root.glob("*.dylib")]:
        for line in run("otool", "-L", str(binary)).splitlines()[1:]:
            name = line.strip().split(" (compatibility version ", 1)[0]
            reject_system_sqlite(name)
            if name.startswith(("/usr/lib/", "/System/Library/")):
                continue
            if not name.startswith("@loader_path/") or not (root / name[len("@loader_path/"):]).is_file():
                raise ValueError(f"Unbundled dependency: {name}")
    licenses = root / "licenses"
    notices = [p for p in prefix.iterdir() if p.is_file() and p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE"))]
    if not notices:
        header = (prefix / "include/sqlite3.h").read_text()
        notice = header.split("*************************************************************************", 1)[0]
        if "The author disclaims copyright" not in notice:
            raise ValueError("Missing SQLite public-domain notice")
        (licenses / "sqlite-LICENSE").write_text(notice + "*/\n")
    for notice in notices:
        shutil.copyfile(notice, licenses / ("sqlite-" + notice.name))


def reject_system_sqlite(name):
    if name.startswith("/usr/lib/libsqlite3"):
        raise ValueError("SVN must use bundled SQLite, not system SQLite")
