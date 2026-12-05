import hashlib
import io
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("cef-sdk.ps1").resolve()


class SdkTests(unittest.TestCase):
    def test_upgrade_matches_clean_sdk(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def extract(folder, files):
                archive = root / "fixture.tar"
                with tarfile.open(archive, "w") as tar:
                    for name, data in files.items():
                        info = tarfile.TarInfo("sdk/" + name)
                        info.size = len(data)
                        tar.addfile(info, io.BytesIO(data))
                digest = hashlib.sha1(archive.read_bytes()).hexdigest()
                cmd = ["pwsh", "-NoProfile", "-File", str(SCRIPT), str(root / folder), str(archive), digest]
                return Path(subprocess.check_output(cmd, text=True).strip())
            extract("upgrade", {"current.dll": b"old", "retired.dll": b"retired"})
            files = {"current.dll": b"new"}
            updated, clean = extract("upgrade", files), extract("clean", files)
            contents = lambda p: {f.name: f.read_bytes() for f in p.iterdir() if f.is_file()}
            self.assertEqual(contents(updated), contents(clean))
            self.assertEqual((updated / "current.dll").read_bytes(), b"new")


if __name__ == "__main__":
    unittest.main()
