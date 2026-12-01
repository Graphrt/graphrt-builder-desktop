"""Tests of scripts/release-ready.py. Run: python3 -m unittest discover -s scripts/tests"""

import importlib.util
import pathlib
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "release-ready.py"
_spec = importlib.util.spec_from_file_location("release_ready", SCRIPT)
release_ready = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(release_ready)

VERSION = "0.3.0"
BASE = f"https://github.com/Graphrt/graphrt-builder-desktop/releases/download/v{VERSION}"
LINUX_WINDOWS_KEYS = {
    "linux-aarch64": f"graphrt_{VERSION}_aarch64.AppImage",
    "linux-aarch64-appimage": f"graphrt_{VERSION}_aarch64.AppImage",
    "linux-aarch64-deb": f"graphrt_{VERSION}_arm64.deb",
    "linux-aarch64-rpm": f"graphrt-{VERSION}-1.aarch64.rpm",
    "linux-x86_64": f"graphrt_{VERSION}_amd64.AppImage",
    "linux-x86_64-appimage": f"graphrt_{VERSION}_amd64.AppImage",
    "linux-x86_64-deb": f"graphrt_{VERSION}_amd64.deb",
    "linux-x86_64-rpm": f"graphrt-{VERSION}-1.x86_64.rpm",
    "windows-x86_64": f"graphrt_{VERSION}_x64-setup.exe",
    "windows-x86_64-msi": f"graphrt_{VERSION}_x64_en-US.msi",
    "windows-x86_64-nsis": f"graphrt_{VERSION}_x64-setup.exe",
}
MAC_ARCHIVE = f"graphrt_{VERSION}_universal.app.tar.gz"


def release(macos: bool = False):
    bundles = release_ready.required_bundles(VERSION)
    assets = bundles + [f"{b}.sig" for b in bundles]
    keys = dict(LINUX_WINDOWS_KEYS)
    if macos:
        assets += [f"graphrt_{VERSION}_universal.dmg", MAC_ARCHIVE, f"{MAC_ARCHIVE}.sig"]
        keys.update({"darwin-aarch64": MAC_ARCHIVE, "darwin-x86_64": MAC_ARCHIVE})
    assets.append("latest.json")
    latest = {
        "version": VERSION,
        "platforms": {k: {"url": f"{BASE}/{v}", "signature": "sig"} for k, v in keys.items()},
    }
    sums = "".join(f"{'0' * 64}  {name}\n" for name in assets)
    return assets + ["SHA256SUMS"], latest, sums


class ReleaseReadyTest(unittest.TestCase):
    def test_windows_and_linux_without_macos_is_ready(self):
        self.assertEqual(release_ready.problems(VERSION, *release()), [])

    def test_with_macos_is_ready(self):
        self.assertEqual(release_ready.problems(VERSION, *release(macos=True)), [])

    def test_macos_required_but_missing(self):
        found = release_ready.problems(VERSION, *release(), require_macos=True)
        self.assertIn(f"missing macOS bundle graphrt_{VERSION}_universal.dmg", found)
        self.assertIn("latest.json has no platform darwin-aarch64", found)

    def test_macos_attached_but_not_in_latest_json(self):
        assets, latest, sums = release(macos=True)
        del latest["platforms"]["darwin-x86_64"]
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertEqual(found, ["latest.json has no platform darwin-x86_64"])

    def test_missing_linux_bundle(self):
        assets, latest, sums = release()
        assets.remove(f"graphrt_{VERSION}_arm64.deb")
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertIn(f"missing bundle graphrt_{VERSION}_arm64.deb", found)
        self.assertTrue(any("linux-aarch64-deb points at" in p for p in found))

    def test_missing_signature(self):
        assets, latest, sums = release()
        assets.remove(f"graphrt_{VERSION}_x64-setup.exe.sig")
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertEqual(found, [f"missing signature graphrt_{VERSION}_x64-setup.exe.sig"])

    def test_latest_json_of_another_version(self):
        assets, latest, sums = release()
        latest["version"] = "0.2.9"
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertEqual(found, [f"latest.json is for '0.2.9', not {VERSION}"])

    def test_platform_without_signature(self):
        assets, latest, sums = release()
        latest["platforms"]["windows-x86_64"]["signature"] = ""
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertEqual(found, ["latest.json windows-x86_64 has no signature"])

    def test_sha256sums_must_list_every_asset(self):
        assets, latest, sums = release()
        sums = "\n".join(line for line in sums.splitlines() if "latest.json" not in line)
        found = release_ready.problems(VERSION, assets, latest, sums)
        self.assertEqual(found, ["SHA256SUMS does not list latest.json"])


if __name__ == "__main__":
    unittest.main()
