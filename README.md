<p align="center">
  <img src="src-tauri/icon-source.svg" alt="Graphrt logo" width="80" height="80">
</p>

<h1 align="center">Graphrt Desktop</h1>

<p align="center">
  A desktop app for building, testing and running automation agents on your own computer.
</p>

<p align="center">
  <a href="https://github.com/Graphrt/graphrt-builder-desktop/actions/workflows/ci.yml"><img src="https://github.com/Graphrt/graphrt-builder-desktop/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Graphrt/graphrt-builder-desktop/releases/latest"><img src="https://img.shields.io/github/v/release/Graphrt/graphrt-builder-desktop?color=2DD4BF" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2DD4BF.svg" alt="License: Apache-2.0"></a>
</p>

Describe a job in plain words, review the steps Graphrt drafts, approve a test run, then
schedule the agent or put it online. Agents run on the
[Graphrt runtime](https://github.com/Graphrt/graphrt), on macOS, Windows and Linux.

Website: [graphrt.com](https://graphrt.com) - Contact: [hello@graphrt.com](mailto:hello@graphrt.com)

## Install

Download the app for your system from the
[latest release](https://github.com/Graphrt/graphrt-builder-desktop/releases/latest):

| System | File |
| --- | --- |
| macOS (Apple silicon and Intel) | `.dmg` |
| Windows 10 and 11 (x64) | `.exe` installer or `.msi` |
| Linux (x64, arm64) | `.AppImage`, `.deb` or `.rpm` |

One `.dmg` for every Mac, Apple silicon and Intel. It is signed and notarized by Apple. On
release day it can arrive an hour or two after the other files. Windows installers are not
code signed yet, so SmartScreen may ask first (**More info** -> **Run anyway**). The app
updates itself.

Checksums, supported versions, the plugin runtime and Linux notes:
[docs/install.md](docs/install.md).

## Quick start (from source)

You need Node.js 22+, pnpm 10+, Rust 1.90+ and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
git clone https://github.com/Graphrt/graphrt-builder-desktop.git
cd graphrt-builder-desktop
pnpm install
pnpm dev:desktop   # the desktop app with hot reload (starts Vite on :5173)
```

To work on the UI only, `pnpm dev` serves it at http://localhost:5173 with a sample
backend, no Rust needed. Open `#/screens` to jump to any screen.

| Command | What it does |
| --- | --- |
| `pnpm dev:desktop` | Run the desktop app in development |
| `pnpm dev` | Run the UI in the browser with sample data |
| `pnpm build:desktop` | Build installers for this system into `src-tauri/target/release/bundle` |
| `pnpm test` | Run the frontend tests (Vitest) |
| `scripts/check.sh` | Run the checks CI runs on Linux. Run it before every push |

Plugins need the Node.js plugin runtime. Debug builds use the one the app downloads, a
`node` on `PATH`, or a local copy from `scripts/fetch-node.sh` (optional, about 30 MB;
on Windows run it in Git Bash).

## Features

- **Agent builder**: describe the job, review and edit the drafted steps, test with
  your own inputs, approve, then schedule it or start it on a plugin event.
- **AI models of your choice**: Ollama and other AI tools on your computer, or cloud
  providers with your own keys. Keys are saved in the system's credential store, and copied only when you put an agent online.
- **Approvals**: an agent asks before a tool sends a message, pays or changes data, and
  you can take over a conversation from the Inbox.
- **Chatbots and knowledge bases**: answer customers from your documents, with sources
  under each answer.
- **Plugins, MCP servers and skills**: add tools from the catalog or your own, and
  choose which ones ask first.
- **Runs**: see what each step did, its outputs, charts and files.
- **Put it online**: deploy an agent to Fly.io, Google Cloud Run or AWS Lambda in your own
  account, with the graphrt CLI the app downloads.
- **English and Bahasa Indonesia**: the app starts in your system language.

[CHANGELOG.md](CHANGELOG.md) lists what each release adds; the **Unreleased** section
lists what is on `main` but not in a release yet.

## Documentation

- [Install](docs/install.md): downloads, checksums, updates, plugin runtime, Linux notes
- [Import a project from a folder](docs/import-project.md)
- [Phone access](docs/phone-access.md)
- [Teams: building agents together](docs/teams.md)
- [Privacy and crash reports](docs/privacy.md)
- [Graphrt runtime and CLI](https://github.com/Graphrt/graphrt)

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers setup, checks,
commit style and the project layout. Follow the [Code of Conduct](CODE_OF_CONDUCT.md),
and report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

## License

Licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for attribution
and the use of the Graphrt name and logo.
