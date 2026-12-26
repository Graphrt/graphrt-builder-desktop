# Security policy

graphrt desktop stores model provider keys, connects to apps such as Gmail and
WhatsApp, and runs agents on your computer. We take security reports seriously.

## Reporting a vulnerability

**Do not open a public issue.** Report privately through
[GitHub Security Advisories](https://github.com/Graphrt/graphrt-builder-desktop/security/advisories/new).

Please include:

- the app version and your operating system,
- steps to reproduce,
- the impact you see (secret disclosure, code execution, data loss...).

We aim to acknowledge reports within 3 working days and to ship a fix or
mitigation for confirmed high-severity issues within 30 days. We credit
reporters in the release notes unless you prefer otherwise.

## Supported versions

Until 1.0, only the latest minor release receives security fixes.

| Version | Supported |
| --- | --- |
| 0.4.x | yes |
| < 0.4 | no, update to the latest release |

Update to 0.4.13 or newer. It fixes RUSTSEC-2026-0709 in the JavaScript engine of code
steps. An agent that is already online keeps the old engine until you update it: open the
agent and click **Update** in its online panel. **Resume** a paused agent first. An agent that
runs your own server image has no **Update** button: choose an image with graphrt 2.1.1 or
newer under **Advanced** when you put it online.

## Scope

In scope, for example:

- API keys or other secrets appearing in logs, exported files, the web view or
  error messages;
- loosening of the content security policy, or remote content able to call
  Tauri commands;
- path traversal or unexpected file access through the desktop shell.

Vulnerabilities in the agent runtime itself belong to
[graphrt](https://github.com/Graphrt/graphrt/security).
