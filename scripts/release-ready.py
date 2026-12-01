#!/usr/bin/env python3
"""Check that a draft release is complete enough to publish.

Usage:
  scripts/release-ready.py --version 0.2.1 --assets-file names.txt \
      --latest-json latest.json --sha256sums SHA256SUMS [--require-macos]

<names.txt> lists the release's asset names, one per line. The release is ready when:
  - every Windows and Linux bundle is attached with its .sig;
  - latest.json is for <version> and has every Windows and Linux updater platform, each
    pointing at an attached bundle of this version with a signature;
  - macOS: when any macOS bundle is attached (or --require-macos), the universal .dmg and
    .app.tar.gz(.sig) are there and latest.json has the darwin platforms. Without macOS
    bundles the release ships without macOS;
  - SHA256SUMS lists every other asset.
Prints each problem and exits 1 when there is one. Used by scripts/publish-release.sh.
Standard library only.
"""

import argparse
import json
import sys


def required_bundles(version: str) -> list[str]:
    return [
        f"graphrt-{version}-1.aarch64.rpm",
        f"graphrt-{version}-1.x86_64.rpm",
        f"graphrt_{version}_aarch64.AppImage",
        f"graphrt_{version}_amd64.AppImage",
        f"graphrt_{version}_amd64.deb",
        f"graphrt_{version}_arm64.deb",
        f"graphrt_{version}_x64-setup.exe",
        f"graphrt_{version}_x64_en-US.msi",
    ]


def macos_bundles(version: str) -> list[str]:
    return [f"graphrt_{version}_universal.dmg", f"graphrt_{version}_universal.app.tar.gz"]


LINUX_WINDOWS_PLATFORMS = [
    "linux-aarch64",
    "linux-aarch64-appimage",
    "linux-aarch64-deb",
    "linux-aarch64-rpm",
    "linux-x86_64",
    "linux-x86_64-appimage",
    "linux-x86_64-deb",
    "linux-x86_64-rpm",
    "windows-x86_64",
    "windows-x86_64-msi",
    "windows-x86_64-nsis",
]
MACOS_PLATFORMS = ["darwin-aarch64", "darwin-x86_64"]


def problems(
    version: str,
    assets: list[str],
    latest: dict,
    sha256sums: str,
    require_macos: bool = False,
) -> list[str]:
    found: list[str] = []
    names = set(assets)

    for bundle in required_bundles(version):
        if bundle not in names:
            found.append(f"missing bundle {bundle}")
        elif not bundle.endswith(".dmg") and f"{bundle}.sig" not in names:
            found.append(f"missing signature {bundle}.sig")

    has_macos = any(n.endswith((".dmg", ".app.tar.gz")) for n in names)
    if has_macos or require_macos:
        for bundle in macos_bundles(version):
            if bundle not in names:
                found.append(f"missing macOS bundle {bundle}")
        if f"graphrt_{version}_universal.app.tar.gz.sig" not in names:
            found.append(f"missing signature graphrt_{version}_universal.app.tar.gz.sig")

    if latest.get("version") != version:
        found.append(f"latest.json is for {latest.get('version')!r}, not {version}")
    platforms = latest.get("platforms") or {}
    expected = LINUX_WINDOWS_PLATFORMS + (MACOS_PLATFORMS if has_macos or require_macos else [])
    for key in expected:
        entry = platforms.get(key)
        if not entry:
            found.append(f"latest.json has no platform {key}")
            continue
        url = entry.get("url", "")
        asset = url.rsplit("/", 1)[-1]
        if f"/download/v{version}/" not in url or asset not in names:
            found.append(f"latest.json {key} points at {url!r}, not an asset of v{version}")
        if not entry.get("signature"):
            found.append(f"latest.json {key} has no signature")

    listed = set()
    for line in sha256sums.splitlines():
        parts = line.split()
        if len(parts) == 2:
            listed.add(parts[1].lstrip("*"))
    for name in sorted(names - {"SHA256SUMS"}):
        if name not in listed:
            found.append(f"SHA256SUMS does not list {name}")
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--version", required=True)
    parser.add_argument("--assets-file", required=True)
    parser.add_argument("--latest-json", required=True)
    parser.add_argument("--sha256sums", required=True)
    parser.add_argument("--require-macos", action="store_true")
    args = parser.parse_args()
    with open(args.assets_file, encoding="utf-8") as handle:
        assets = [line.strip() for line in handle if line.strip()]
    with open(args.latest_json, encoding="utf-8") as handle:
        latest = json.load(handle)
    with open(args.sha256sums, encoding="utf-8") as handle:
        sums = handle.read()
    found = problems(args.version, assets, latest, sums, args.require_macos)
    for problem in found:
        print(f"not ready: {problem}")
    if not found:
        macos = any(n.endswith(".dmg") for n in assets)
        print(f"ready: v{args.version}, Windows and Linux{', macOS' if macos else ', without macOS'}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
