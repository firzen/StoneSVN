"""Archive boundary and deployment-target regressions for pinned SVN reuse."""
import hashlib
import importlib.util
import io
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("runtime", Path(__file__).with_name("reuse-macos-svn.py"))
runtime = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runtime)


class RuntimeTests(unittest.TestCase):
    def test_system_sqlite_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "bundled SQLite"):
            runtime.reject_system_sqlite("/usr/lib/libsqlite3.dylib")
        runtime.reject_system_sqlite("@loader_path/libsqlite3.0.dylib")

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def archive(self, extra=(), licenses=True):
        archive = self.root / "app.tar.gz"
        entries = [("svn", b"#!/bin/sh\n"), ("svn-bin", b"binary")]
        if licenses:
            entries.append(("licenses/LICENSE", b"license"))
        with tarfile.open(archive, "w:gz") as output:
            for name, content in entries:
                info = tarfile.TarInfo(runtime.PREFIX + name)
                info.size = len(content)
                info.mode = 0o755
                output.addfile(info, io.BytesIO(content))
            for entry in extra:
                output.addfile(entry, io.BytesIO(b"x" * entry.size) if entry.isfile() else None)
        return archive

    def test_hash_verifies_actual_bytes_and_rejects_tampering(self):
        archive = self.archive()
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        runtime.verify_archive(archive, digest)
        archive.write_bytes(archive.read_bytes() + b"tampered")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            runtime.verify_archive(archive, digest)

    def test_download_retries_partial_response_before_accepting_verified_bytes(self):
        target = self.root / "download.tar.gz"
        payload = b"verified complete archive"
        expected = hashlib.sha256(payload).hexdigest()
        calls = []
        def download(command, **kwargs):
            calls.append(command)
            self.assertTrue(kwargs["check"])
            self.assertEqual(kwargs["timeout"], 200)
            target.write_bytes(b"partial" if len(calls) == 1 else payload)
            if len(calls) == 1:
                raise runtime.subprocess.CalledProcessError(28, command)
        with patch.object(runtime.subprocess, "run", side_effect=download), patch.object(runtime.time, "sleep"):
            runtime.download_archive(target, expected)
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0][:2], ["curl", "--disable"])
        self.assertEqual(calls[0][calls[0].index("--proto") + 1], "=https")
        self.assertEqual(target.read_bytes(), payload)

    def test_download_exhaustion_removes_every_invalid_response(self):
        target = self.root / "download.tar.gz"
        def download(*args, **kwargs):
            target.write_bytes(b"invalid")
        with patch.object(runtime.subprocess, "run", side_effect=download) as opener, patch.object(runtime.time, "sleep"), self.assertRaisesRegex(ValueError, "SHA256"):
            runtime.download_archive(target, "0" * 64)
        self.assertEqual(opener.call_count, 3)
        self.assertFalse(target.exists())

    def test_cached_archive_cannot_bypass_pinned_hash(self):
        cached = self.root / "cached.tar.gz"
        cached.write_bytes(b"tampered cache")
        destination = self.root / "out"
        with patch.object(sys, "argv", ["runtime", str(destination)]), patch.dict(runtime.os.environ, {"STONESVN_PINNED_SVN_ARCHIVE": str(cached)}), patch.object(runtime, "download_archive") as download:
            with self.assertRaisesRegex(ValueError, "SHA256"):
                runtime.main()
            download.assert_not_called()
        self.assertFalse(destination.exists())
        self.assertEqual(cached.read_bytes(), b"tampered cache")

    def test_only_runtime_is_extracted_with_licenses(self):
        outside = tarfile.TarInfo("StoneSVN.app/Contents/MacOS/StoneSVN")
        outside.size = 1
        runtime.extract_runtime(self.archive([outside]), self.root / "out")
        self.assertEqual((self.root / "out/svn-bin").read_bytes(), b"binary")
        self.assertEqual((self.root / "out/licenses/LICENSE").read_bytes(), b"license")
        self.assertFalse((self.root / "out/StoneSVN").exists())

    def test_parent_traversal_is_rejected(self):
        entry = tarfile.TarInfo(runtime.PREFIX + "../escaped")
        entry.size = 1
        with self.assertRaisesRegex(ValueError, "Unsafe"):
            runtime.extract_runtime(self.archive([entry]), self.root / "out")
        self.assertFalse((self.root / "escaped").exists())

    def test_links_and_duplicate_files_are_rejected(self):
        for kind in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.REGTYPE):
            with self.subTest(kind=kind):
                entry = tarfile.TarInfo(runtime.PREFIX + "svn")
                entry.type = kind
                entry.linkname = "../../outside"
                with self.assertRaisesRegex(ValueError, "links, special or duplicate"):
                    runtime.extract_runtime(self.archive([entry]), self.root / kind.decode())

    def test_missing_licenses_and_content_limit_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "licenses"):
            runtime.extract_runtime(self.archive(licenses=False), self.root / "out")
        with patch.object(runtime, "MAX_CONTENT", 1), self.assertRaisesRegex(ValueError, "limit"):
            runtime.extract_runtime(self.archive(), self.root / "bounded")

    def test_deployment_reads_build_and_legacy_commands_only(self):
        runtime.check_deployment("Load command 1\n cmd LC_BUILD_VERSION\n minos 15.0\n sdk 27.2\nLoad command 2\n cmd LC_ID_DYLIB\n current version 27.2")
        runtime.check_deployment("Load command 1\n cmd LC_VERSION_MIN_MACOSX\n version 11.0\n sdk 27.2")
        with self.assertRaisesRegex(ValueError, "exceeds"):
            runtime.check_deployment("Load command 1\n cmd LC_BUILD_VERSION\n minos 27.2")
        with self.assertRaisesRegex(ValueError, "Missing"):
            runtime.check_deployment("Load command 1\n cmd LC_ID_DYLIB\n current version 1.2")


if __name__ == "__main__":
    unittest.main()
