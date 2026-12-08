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
        class Broken(io.BytesIO):
            def read(self, size=-1):
                if self.tell():
                    raise OSError("connection interrupted")
                return super().read(size)
        target = self.root / "download.tar.gz"
        payload = b"verified complete archive"
        expected = hashlib.sha256(payload).hexdigest()
        with patch.object(runtime.urllib.request, "urlopen", side_effect=[Broken(b"partial"), io.BytesIO(payload)]) as opener, patch.object(runtime.time, "sleep"):
            runtime.download_archive(target, expected)
        self.assertEqual(opener.call_count, 2)
        self.assertEqual(target.read_bytes(), payload)

    def test_download_exhaustion_removes_every_invalid_response(self):
        target = self.root / "download.tar.gz"
        with patch.object(runtime.urllib.request, "urlopen", side_effect=lambda *a, **k: io.BytesIO(b"invalid")) as opener, patch.object(runtime.time, "sleep"), self.assertRaisesRegex(ValueError, "SHA256"):
            runtime.download_archive(target, "0" * 64)
        self.assertEqual(opener.call_count, 3)
        self.assertFalse(target.exists())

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
