# Importing from a private GitHub repository in Graphrt Studio

Studio's "From GitHub" opens **public** repositories only: the team server downloads the zip GitHub
makes of a public repository. A business user with a private repository had one answer, "download
the zip yourself and upload it". This page compares the ways to do better, says which one Studio
uses, and how it works. (The desktop app is not affected: it clones with the Git or GitHub CLI
sign-in the computer already has.)

Studio's rule stays: **it never asks for a GitHub password, and never takes a pasted token.**

## Options

| | (a) Graphrt GitHub App | (b) GitHub OAuth app | (c) Deploy key / pasted token | (d) Upload zip only |
|---|---|---|---|---|
| What the person does | Clicks *Connect GitHub*, picks the repositories on github.com, comes back and picks one from a list | Clicks *Sign in with GitHub*, approves the `repo` scope | Creates a key or fine-grained token on GitHub, copies it into Studio | Downloads the zip on GitHub, uploads it |
| Access Graphrt gets | Read-only *Contents* (and *Metadata*) on **the repositories the person picked**, nothing else | The OAuth `repo` scope: read **and write** to **every** private repository the person can reach (OAuth apps have no read-only private scope) | Whatever the person gave the key or token; a deploy key is one repository, read-only if chosen | Only the files the person chose |
| Secret stored | None per customer. The App's private key (ours) signs a request; GitHub answers with a one-hour key for one repository that is used and thrown away | A long-lived user token per person, refresh tokens | A long-lived secret per repository or person, encrypted at rest | None |
| Security risk | Small: a leaked App key can mint read tokens for every installation (see *Multi-tenant*) | Large: a leaked token writes to all of a person's repositories; broad consent screen scares business users | Large: people paste secrets into a web form, often over-scoped classic tokens; rotation and revocation are manual | None |
| Multi-tenant | One App, many installations; each team stores only its installation ids | Token per person, tied to a person who may leave the team | A secret per team or person in the team's store | None |
| Works for organizations | Yes, owners approve the install; org policies apply | Org must allow the OAuth app | Org may forbid tokens or deploy keys | Yes |
| Revocation | The owner removes the repository from the App on GitHub: effect at the next import; or *Disconnect* in Studio | Revoke the app in GitHub settings | Delete the key or token on GitHub | n/a |
| Work to build | Medium (about 3 to 4 days): App setup on GitHub, server code (App key, install callback, token minting, repository list, download), UI, deploy secret | Medium (2 to 3 days) but unsafe | Medium (2 days) plus an encrypted store and rotation story | Done |

### Recommendation: (a), a separate Graphrt GitHub App for Studio

- It is the only option that is read-only, limited to the repositories the person picked, and
  stores no customer secret. Business users see a familiar GitHub screen and never copy a token.
- (b) is too broad for a read-only job. (c) breaks the rule above. (d) stays as the fallback and is
  still offered everywhere (a zip is also the right answer for a one-off project).

### Reuse the marketplace App? No: a separate App

The App the plugin marketplace uses (`MARKETPLACE_APP_CLIENT_ID` and `MARKETPLACE_APP_PRIVATE_KEY`
of the `catalog-release` environment in the plugins repository's CI) opens draft review pull
requests: it has **Contents and Pull requests read/write** on one repository, its key lives in a
GitHub Actions environment, and it is not meant to be installed by customers. Reusing it would give
every customer install write permission and put a CI secret on the team servers. Studio gets its
own App, **Graphrt Studio**:

- Repository permissions: **Contents: Read-only**, **Metadata: Read-only** (always on). Nothing else, no
  account permissions, no webhooks.
- Installable by any account (public App), because customers install it on their own accounts.
- *Request user authorization (OAuth) during installation*: on, so the install callback proves
  *who* installed (below).
- Setup URL: `https://<team>.studio.graphrt.com/auth/github/callback`, with *Redirect on update* off.
  One Setup URL serves one team; see *Multi-tenant* for more teams.

## How it works in Studio

1. **Connect** (team owner, once). *Private repository* > *Connect GitHub* sends the browser to
   `/auth/github/connect`, which redirects to
   `https://github.com/apps/<app>/installations/new?state=<signed state>`. The state is an HMAC of the
   person's session and the time (10 minutes), so a callback not started from this session is refused.
2. **GitHub** asks the person to choose the account and the repositories ("Only select repositories"
   is the default Studio suggests). GitHub sends the browser back to the Setup URL with
   `installation_id`, `setup_action` and, because user authorization is on, a `code`.
3. **Callback.** `installation_id` in the URL is not proof of anything (anyone can type one). The server
   exchanges `code` for a user token, asks GitHub for *that user's* installations
   (`GET /user/installations`), and keeps the installation only if the id is in the list. The user
   token is discarded at once. The server then stores `{installation id, account, selection}` for the
   team (not secret) and sends the person back to Import with `?github=connected`.
4. **Pick a repository.** `github_app_repositories` signs a short JWT with the App key (RS256, 9
   minutes), asks GitHub for an installation token, lists the repositories it can see, and the page
   shows them in a list (private ones marked). Nothing is typed.
5. **Import.** `download_github_app_project` mints an installation token **limited to that one
   repository** with `contents: read` and a one-hour life, downloads the zip
   (`GET /repos/{owner}/{repo}/zipball/{ref}`; the redirect to `codeload.github.com` is followed without
   the token), and unpacks it like an uploaded zip (`projects::github::unpack_repository_archive`):
   same size limits, same path checks, nothing runs. The token is dropped when the call ends.

## Token storage

- **Per customer: nothing secret.** Only the installation id, the account name and whether all or
  selected repositories were shared (a small JSON file on the team's data volume). Installation tokens
  are made when needed, are never written to disk or logs, and never reach the page.
- **The App private key (ours)** is a secret of the Studio deployment, in the same AWS Secrets Manager
  secret as the other `STUDIO_*` secrets and handed to the container as an environment variable, like
  the session key. It is never in the image or the repository.

## Multi-tenant

- A Studio server serves **one team** (one process per team). The App is shared, so each team server
  needs the App key to mint tokens. **Risk:** a compromise of one team's server exposes a key that
  can mint read tokens for the installations of every customer. Accepted for the first teams, which
  are all run by us; **hardening before open signup:** a small token broker in the hub account holds
  the key, each team server asks it for a token for *its own* installation ids only (the broker checks
  the id against the team it recorded at connect time), and no team server holds the key. The server
  code already mints tokens behind one small interface so the broker replaces the local signer
  without changing the page.
- An installation belongs to the team that completed the callback with a verified user. Another team
  cannot claim it: the verification in step 3 needs the installing person's GitHub identity.
- Roles: owners connect and disconnect; operators list repositories and import; viewers cannot import.
  Everyone on the team can import from any repository of the team's installations: connecting is a
  team decision and the page says so.
- More than one team: each team's server needs its own Setup URL, but a GitHub App has one. Use one
  Setup URL on a stable host (the broker, or `studio.graphrt.com`) that hands the callback to the
  right team through the signed state. Until then the App serves the teams whose server is the Setup URL.

## What the owner has to do by hand

> **Push to GitHub** (`push-to-github.md`) uses the same App and needs it to be allowed to write: when you create it,
> take the permissions listed there (Contents, Pull requests and Administration: read and write). Import still
> asks GitHub for read-only tokens, so it never writes.

1. On GitHub (organization *Graphrt* > Settings > Developer settings > GitHub Apps > New): create
   **Graphrt Studio** with the permissions and settings above (Contents: read-only; request user
   authorization during installation: on; Setup URL as above; callback URL the same; webhook off;
   *Any account* can install).
2. Generate a **private key** (PEM) and note the App id, the client id, and generate a **client secret**.
3. Put these in the Studio deployment's secrets (see the deployment's README): `STUDIO_GITHUB_APP_PRIVATE_KEY`,
   `STUDIO_GITHUB_APP_CLIENT_SECRET`; and in its settings: `STUDIO_GITHUB_APP_ID`,
   `STUDIO_GITHUB_APP_CLIENT_ID`, `STUDIO_GITHUB_APP_SLUG`. Without them the feature stays off and the
   page shows what it showed before (public link and zip).
4. Install the App on a test account and import a private repository once to check it end to end.
