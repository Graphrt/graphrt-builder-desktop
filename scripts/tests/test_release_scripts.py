"""Tests of adding macOS to a published release and of scripts/run-with-retry.sh.

Run: python3 -m unittest discover -s scripts/tests

No network and no GitHub: the finalize script is run against a stub `gh` that keeps a
release in a temporary folder.
"""

import hashlib
import importlib.util
import json
import os
import pathlib
import stat
import subprocess
import tempfile
import textwrap
import unittest

SCRIPTS = pathlib.Path(__file__).resolve().parents[1]
REPO = "Graphrt/graphrt-builder-desktop"
VERSION = "0.4.0"

_spec = importlib.util.spec_from_file_location("release_manifest", SCRIPTS / "release-manifest.py")
release_manifest = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(release_manifest)

LINUX_WINDOWS = [
    f"graphrt-{VERSION}-1.aarch64.rpm",
    f"graphrt-{VERSION}-1.x86_64.rpm",
    f"graphrt_{VERSION}_aarch64.AppImage",
    f"graphrt_{VERSION}_amd64.AppImage",
    f"graphrt_{VERSION}_amd64.deb",
    f"graphrt_{VERSION}_arm64.deb",
    f"graphrt_{VERSION}_x64-setup.exe",
    f"graphrt_{VERSION}_x64_en-US.msi",
]
MACOS = [f"graphrt_{VERSION}_universal.dmg", f"graphrt_{VERSION}_universal.app.tar.gz"]

# A stand-in for `gh`: one release kept in $FAKE_GH_DIR (release.json, assets/, body.md).
FAKE_GH = textwrap.dedent(
    """\
    #!/usr/bin/env python3
    import json, os, pathlib, shutil, sys
    root = pathlib.Path(os.environ["FAKE_GH_DIR"])
    state = json.loads((root / "release.json").read_text())
    assets = root / "assets"
    args = sys.argv[1:]
    log = root / "calls.log"
    log.write_text((log.read_text() if log.exists() else "") + " ".join(args) + "\\n")
    if args[0] == "release" and args[1] == "upload":
        files = [a for a in args[3:] if not a.startswith("--") and a != "Graphrt/graphrt-builder-desktop"]
        for f in files:
            shutil.copy(f, assets / pathlib.Path(f).name)
        sys.exit(0)
    if args[0] == "api":
        rest = [a for a in args[1:]]
        if "PATCH" in rest:
            for a in rest:
                if a.startswith("body=@"):
                    (root / "body.md").write_text(pathlib.Path(a[6:]).read_text())
            sys.exit(0)
        path = next(a for a in rest if a.startswith("repos/"))
        if path.startswith("repos/") and "/releases?per_page" in path:
            print(f"{state['id']} {'true' if state['draft'] else 'false'}")
        elif "/assets?per_page" in path:
            for i, p in enumerate(sorted(assets.iterdir())):
                print(f"{i}\\t{p.name}")
        elif "/releases/assets/" in path:
            idx = int(path.rsplit("/", 1)[1])
            sys.stdout.buffer.write(sorted(assets.iterdir())[idx].read_bytes())
        else:
            print((root / "body.md").read_text())
        sys.exit(0)
    sys.exit(f"unexpected gh call: {args}")
    """
)


def sha(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def make_release(root: pathlib.Path, *, with_macos: bool, draft: bool = False) -> None:
    """A release with Linux and Windows (and macOS) assets, its latest.json and SHA256SUMS."""
    assets = root / "assets"
    assets.mkdir()
    names = LINUX_WINDOWS + (MACOS if with_macos else [])
    for name in names:
        (assets / name).write_bytes(f"bytes of {name}".encode())
        # the updater signature of a bundle (the .dmg has none)
        if not name.endswith(".dmg"):
            (assets / f"{name}.sig").write_text(f"signature of {name}\n")
    out = root / "gen"
    subprocess.run(
        [
            "python3", str(SCRIPTS / "release-manifest.py"), "--assets-dir", str(assets),
            "--version", VERSION, "--repository", REPO, "--notes-file", str(root / "notes.md"),
            "--output-dir", str(out), *(["--macos-signed"] if with_macos else []),
        ],
        check=True, capture_output=True,
    )
    manifest = json.loads((out / "latest.json").read_text())
    manifest["pub_date"] = "2026-12-04T23:00:00Z"
    (assets / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    lines = "".join(f"{sha(p)}  {p.name}\n" for p in sorted(assets.iterdir()))
    (assets / "SHA256SUMS").write_text(lines)
    (root / "release.json").write_text(json.dumps({"id": 7, "draft": draft}))
    (root / "body.md").write_text(
        "## What's new\n\nnotes\n\n<!-- linux:start -->\nLINUX BLOCK\n<!-- linux:end -->\n\n"
        "<!-- windows:start -->\nWINDOWS BLOCK\n<!-- windows:end -->\n\n"
        "<!-- macos:start -->\n**macOS**: not in this release yet.\n<!-- macos:end -->\n"
    )


def run_finalize(root: pathlib.Path, *flags: str) -> subprocess.CompletedProcess:
    bin_dir = root / "bin"
    bin_dir.mkdir(exist_ok=True)
    gh = bin_dir / "gh"
    gh.write_text(FAKE_GH)
    gh.chmod(gh.stat().st_mode | stat.S_IEXEC)
    env = dict(os.environ, FAKE_GH_DIR=str(root), PATH=f"{bin_dir}:{os.environ['PATH']}",
               GITHUB_REPOSITORY=REPO)
    return subprocess.run(
        [str(SCRIPTS / "finalize-release.sh"), f"v{VERSION}", *flags],
        env=env, capture_output=True, text=True, cwd=SCRIPTS.parent,
    )


class MergeWithExistingTest(unittest.TestCase):
    def manifest(self, bundles):
        sigs = {n: f"sig {n}\n" for n in bundles if not n.endswith(".dmg")}
        return release_manifest.build_manifest(
            bundles, sigs, VERSION, REPO, "new notes", "2026-12-05T00:00:00Z"
        )

    def test_adds_darwin_and_keeps_notes_and_date(self):
        existing = self.manifest(LINUX_WINDOWS)
        existing["notes"], existing["pub_date"] = "old notes", "2026-12-04T23:00:00Z"
        merged = release_manifest.merge_with_existing(self.manifest(LINUX_WINDOWS + MACOS), existing)
        self.assertEqual(merged["notes"], "old notes")
        self.assertEqual(merged["pub_date"], "2026-12-04T23:00:00Z")
        self.assertIn("darwin-aarch64", merged["platforms"])
        self.assertIn("darwin-x86_64-app", merged["platforms"])
        for key, entry in existing["platforms"].items():
            self.assertEqual(merged["platforms"][key], entry)

    def test_a_changed_linux_or_windows_entry_is_refused(self):
        existing = self.manifest(LINUX_WINDOWS)
        new = self.manifest(LINUX_WINDOWS + MACOS)
        new["platforms"]["windows-x86_64"]["signature"] = "another"
        with self.assertRaisesRegex(release_manifest.ReleaseError, "windows-x86_64"):
            release_manifest.merge_with_existing(new, existing)

    def test_a_missing_or_extra_linux_entry_is_refused(self):
        existing = self.manifest(LINUX_WINDOWS)
        new = self.manifest(LINUX_WINDOWS[1:] + MACOS)
        with self.assertRaises(release_manifest.ReleaseError):
            release_manifest.merge_with_existing(new, existing)

    def test_another_version_is_refused(self):
        existing = self.manifest(LINUX_WINDOWS)
        existing["version"] = "0.3.4"
        with self.assertRaises(release_manifest.ReleaseError):
            release_manifest.merge_with_existing(self.manifest(LINUX_WINDOWS + MACOS), existing)


class AddMacosToPublishedReleaseTest(unittest.TestCase):
    def setUp(self):
        self._dir = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self._dir.name)
        (self.root / "notes.md").write_text("notes\n")
        make_release(self.root, with_macos=False)
        self.before = {p.name: p.read_bytes() for p in (self.root / "assets").iterdir()}
        # what the macOS job uploads first
        for name in MACOS:
            (self.root / "assets" / name).write_bytes(f"bytes of {name}".encode())
        (self.root / "assets" / f"{MACOS[1]}.sig").write_text(f"signature of {MACOS[1]}\n")

    def tearDown(self):
        self._dir.cleanup()

    def test_refuses_a_published_release_without_the_macos_flag(self):
        result = run_finalize(self.root)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("only macOS can be added", result.stderr)

    def test_adds_only_darwin_and_leaves_everything_else_as_it_was(self):
        result = run_finalize(self.root, "--macos-signed")
        self.assertEqual(result.returncode, 0, result.stderr)
        assets = self.root / "assets"
        new_manifest = json.loads((assets / "latest.json").read_text())
        old_manifest = json.loads(self.before["latest.json"])
        for key, entry in old_manifest["platforms"].items():
            self.assertEqual(new_manifest["platforms"][key], entry, key)
        self.assertEqual(new_manifest["pub_date"], old_manifest["pub_date"])
        self.assertEqual(new_manifest["notes"], old_manifest["notes"])
        self.assertEqual(
            sorted(k for k in new_manifest["platforms"] if k.startswith("darwin-")),
            ["darwin-aarch64", "darwin-aarch64-app", "darwin-x86_64", "darwin-x86_64-app"],
        )
        # Linux and Windows files untouched
        for name, data in self.before.items():
            if name not in ("latest.json", "SHA256SUMS"):
                self.assertEqual((assets / name).read_bytes(), data, name)
        # SHA256SUMS lists every asset but itself, with the right hashes
        sums = dict(line.split("  ", 1)[::-1] for line in (assets / "SHA256SUMS").read_text().splitlines())
        for p in assets.iterdir():
            if p.name != "SHA256SUMS":
                self.assertEqual(sums[p.name], sha(p), p.name)
        body = (self.root / "body.md").read_text()
        self.assertIn("LINUX BLOCK", body)
        self.assertIn("WINDOWS BLOCK", body)
        self.assertNotIn("not in this release yet", body)
        self.assertIn("notarized by Apple", body)
        # the published release was never switched to a draft or renamed
        calls = (self.root / "calls.log").read_text()
        self.assertNotIn("draft=", calls)
        self.assertNotIn("--draft", calls)

    def test_a_linux_bundle_that_differs_from_its_checksum_stops_everything(self):
        assets = self.root / "assets"
        (assets / LINUX_WINDOWS[0]).write_bytes(b"replaced")
        snapshot = {p.name: p.read_bytes() for p in assets.iterdir()}
        result = run_finalize(self.root, "--macos-signed")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual({p.name: p.read_bytes() for p in assets.iterdir()}, snapshot)

    def test_running_it_twice_gives_the_same_files(self):
        self.assertEqual(run_finalize(self.root, "--macos-signed").returncode, 0)
        first = {p.name: p.read_bytes() for p in (self.root / "assets").iterdir()}
        self.assertEqual(run_finalize(self.root, "--macos-signed").returncode, 0)
        second = {p.name: p.read_bytes() for p in (self.root / "assets").iterdir()}
        self.assertEqual(first, second)


class RunWithRetryTest(unittest.TestCase):
    def run_script(self, body: str, pattern="transient", attempts="3"):
        with tempfile.TemporaryDirectory() as tmp:
            counter = pathlib.Path(tmp) / "count"
            counter.write_text("0")
            command = pathlib.Path(tmp) / "cmd.sh"
            command.write_text(
                "#!/usr/bin/env bash\nn=$(( $(cat '%s') + 1 )); echo $n > '%s'\n%s\n" % (counter, counter, body)
            )
            command.chmod(0o755)
            result = subprocess.run(
                [str(SCRIPTS / "run-with-retry.sh"), pattern, attempts, "0", "--", str(command)],
                capture_output=True, text=True,
            )
            return result, int(counter.read_text())

    def test_success_runs_once(self):
        result, runs = self.run_script("exit 0")
        self.assertEqual((result.returncode, runs), (0, 1))

    def test_a_transient_failure_is_tried_again_then_succeeds(self):
        result, runs = self.run_script('if [ "$n" -lt 3 ]; then echo transient error; exit 1; fi')
        self.assertEqual((result.returncode, runs), (0, 3))

    def test_a_transient_failure_stops_after_the_last_attempt(self):
        result, runs = self.run_script("echo transient error; exit 7")
        self.assertEqual((result.returncode, runs), (7, 3))

    def test_another_failure_is_not_tried_again(self):
        result, runs = self.run_script("echo something else; exit 5")
        self.assertEqual((result.returncode, runs), (5, 1))

    def test_the_apple_message_matches(self):
        pattern = "A timestamp was expected but was not found"
        result, runs = self.run_script(
            'if [ "$n" -lt 2 ]; then echo "graphrt: A timestamp was expected but was not found."; exit 1; fi',
            pattern=pattern,
        )
        self.assertEqual((result.returncode, runs), (0, 2))


if __name__ == "__main__":
    unittest.main()
