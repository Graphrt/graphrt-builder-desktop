# Installing Graphrt Desktop

## Supported systems

| System | Versions | Notes |
| --- | --- | --- |
| macOS | Apple silicon | Keys and secrets go to the macOS Keychain |
| Windows | 10 (1803+) and 11, x64 | Uses WebView2 (preinstalled on Windows 11; the installer adds it on Windows 10). Keys go to Windows Credential Manager |
| Linux | x64 and arm64, glibc 2.35+ (Ubuntu 22.04, Debian 12, Fedora 36 or newer) | Needs WebKitGTK 4.1, a Secret Service keyring (GNOME Keyring or KWallet) and AppIndicator for the tray icon |

A prebuilt app needs nothing else installed.

## Download

Prebuilt apps are attached to each
[GitHub Release](https://github.com/Graphrt/graphrt-builder-desktop/releases), with a
`SHA256SUMS` file to verify them:

```sh
shasum -a 256 -c SHA256SUMS --ignore-missing    # macOS
sha256sum -c SHA256SUMS --ignore-missing        # Linux
Get-FileHash <file>                             # Windows (PowerShell)
```

| System | File | Install |
| --- | --- | --- |
| macOS | `graphrt_<version>_aarch64.dmg` | Open the `.dmg` and drag graphrt to Applications |
| Windows x64 | `graphrt_<version>_x64-setup.exe` or `graphrt_<version>_x64_en-US.msi` | Run the installer. The `.exe` installs for your user only, without admin rights |
| Linux x64 / arm64 | `.AppImage`, `.deb` or `.rpm` | `.deb`: `sudo apt install ./graphrt_<version>_amd64.deb`. `.rpm`: `sudo dnf install ./graphrt-<version>-1.x86_64.rpm`. `.AppImage`: `chmod +x` it and run it (needs FUSE 2, `libfuse2` on Ubuntu) |

Linux files use `amd64` / `x86_64` or `arm64` / `aarch64` in their names.

**macOS** is attached to a release only once it is signed and notarized, so some
releases have no macOS download yet. The release notes say so; use the latest release
that has a `.dmg`, and the app updates itself from there.

**Windows** installers are not signed with a code signing certificate yet. If
SmartScreen says "Windows protected your PC", click **More info**, then **Run anyway**.

## Updates

Graphrt checks for a new version on launch and every six hours, downloads it in the
background and asks you to restart when it is ready. Nothing restarts on its own: if
agents are running, you can restart when they are idle. **Settings > Updates** has
**Check for updates**, the release notes and an **Automatically download updates**
switch.

Updates are signed, and an update whose signature does not match is rejected. On Linux,
in-app updates replace the `.AppImage`; `.deb` and `.rpm` installs update in-app too (the
system asks for your password).

## Plugin runtime (Node.js)

Plugins run on Node.js 22 LTS, which the app does not bundle and you do not need to
install. The first time you install or set up a plugin, Graphrt asks to download it:
the release pinned in [`scripts/node-version`](../scripts/node-version) comes from
nodejs.org (about 30 MB, about 110 MB on disk), is checked against a SHA-256 built into
the app and goes to `runtime/node-<version>/` in the app data folder. Nothing downloads
without your OK. **Settings > Runner > Plugin runtime** shows it and can remove it.

Plugins that drive a browser (for example a Google Maps scraper or WhatsApp Web)
download Chromium on first use into Playwright's usual cache
(`~/Library/Caches/ms-playwright` on macOS, `%USERPROFILE%\AppData\Local\ms-playwright`
on Windows, `~/.cache/ms-playwright` on Linux): roughly 250 MB to download and 600 MB on
disk.

## Linux notes

- **Tray icon**: Graphrt keeps running agents from the system tray. GNOME hides tray
  icons unless the
  [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/)
  is on (Ubuntu enables it by default). Without a tray icon, closing the window quits
  Graphrt; with one, starting Graphrt again brings the window back.
- **Keys and secrets** are stored through the Secret Service (GNOME Keyring, KWallet).
  On a minimal window manager without one, install and start `gnome-keyring`. On a fresh
  install whose keyring has no default keyring yet, create one in "Passwords and Keys"
  and set it as default. Until then Graphrt treats every key as not set (Ollama and the
  AI tools on your computer keep working), and saving a key says what to do. Keys are
  never written to a plain file.
- **Keeping the computer awake while an agent runs** uses `systemd-inhibit`
  (systemd-logind).
- **Browser plugins**: if Chromium fails to start, install its system libraries once,
  for example `sudo npx playwright install-deps chromium` (needs Node), or your
  distribution's `libnss3`, `libgbm1` and `libasound2` packages.
