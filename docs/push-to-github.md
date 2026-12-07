# Push to GitHub

Next to *Export project (zip)* on an agent's **Source** tab there is a second button, **Push to GitHub**.
It puts the project in a GitHub repository. Import (*From GitHub*) reads it back. It is for the
people who may export: owners and operators of a Studio team, and the single owner of the desktop app
(viewers never see it). The server checks the role too (`github_push_*` are operator commands).

## What is pushed

Exactly what Export writes into the zip, and nothing else: the workflow files, the SQL and instruction
files, `graphrt.yaml` and the README. Never example data. It is the same function
(`projects::built::export_files`) for both, so the two cannot differ; a test unpacks the zip and the
pushed repository and compares them file by file. The wizard shows the same one-line warning as Export
(the SQL may name your clients). Files are written to the top of the repository, or to a folder the
person names.

## The wizard

1. **Where**: a new repository (private unless the person unticks it) under their account or an
   organization, or one that exists (a list the connection can write to, or `owner/repo` typed).
   Studio can only make a new repository in an **organization** (see below); for a personal account
   it says to make an empty repository on GitHub and choose it.
2. **Review**: what would change (new / changed / removed files), how many files are the same already,
   how many other files of the repository are left alone.
   - An empty or new repository gets the project as its first commit on the default branch.
   - A repository with content gets **a new branch and a pull request** by default: nothing changes
     until someone merges it.
   - *Push to the default branch now* needs the person to tick that they have seen the changes. The
     confirmation carries the commit they were shown; if the branch moved meanwhile the push is refused
     and the changes are shown again. The branch is moved forward without force, so a push can never
     rewrite history.
3. **Done**: links to the repository and the pull request, and the address to use in Import.

The destination (repository, folder, which files were pushed) is remembered per agent. The next click
opens straight on step 2 for the same place. A file is removed from the repository only when the app
pushed it before and the project no longer has it; files the app never pushed are never deleted.

## Which authentication, per host

The rule of both hosts: **nobody types a GitHub password or a personal access token.**

| | Desktop | Graphrt Studio |
|---|---|---|
| Who the push is made as | The person's own GitHub account (the sign-in this computer already has) | The *Graphrt Studio* GitHub App installed by the team (a bot, "graphrt-studio[bot]") |
| Where the token comes from | `gh auth token`, else `git credential fill` for github.com (the same sign-in Import uses for private repositories) | A one-hour installation token the server mints with the App's key, limited to the repository and to `contents: write`, used for one call and dropped |
| Stored | Nowhere. Held in memory for one push, never logged, never sent to the page | Nowhere (only the installation id, as for import) |
| New repository | Anywhere the person may create one (own account, organizations) | Organizations where the App has *Administration: write*. A GitHub App cannot create repositories on a personal account |
| Setup by the person | Sign in to GitHub once (`gh auth login`, or Git's own sign-in) | An owner connects GitHub once for the team and approves the write permission |

### Why these choices

- **Desktop, the computer's sign-in.** It is how Import already reaches private repositories, so
  one sign-in covers both, nothing is stored by the app, and the pull request is opened by the person
  (it shows their name). The cost is that a person with no `git` or `gh` and no sign-in has to set one up;
  the wizard says what to do. A device-flow sign-in (below) would remove that step but needs a GitHub App
  client id from the owner.
- **Studio, the GitHub App.** The only option that keeps the rule "no pasted secret, no long-lived
  per-person token" and lets the owner limit which repositories are reachable. OAuth apps would have
  write access to every repository of the person; a pasted token breaks the rule.
- **One App for import and push.** The installation token is minted for one call with only the
  permissions that call needs: import asks for `contents: read` and push for `contents: write` (plus
  `pull_requests: write` for the pull request). Asking for fewer permissions than the App has is
  allowed, so import stays read-only in practice, and the team connects GitHub once. The price is that
  the consent screen on GitHub now says "read and write", so the App page and the Studio screen say
  why. A separate second App would keep the import consent read-only but make every team connect twice;
  it is a single-sentence change on the server if the owner prefers it (see *Decision for the owner*).

### Option left out: OAuth device flow on the desktop

The same *Graphrt Studio* App can also sign a desktop person in without `gh` (GitHub's device flow:
the app shows a short code, the person types it on github.com, the app gets a user token). It needs
*Enable Device Flow* on the App and its client id in the desktop build, and a place to keep the user token
(the OS keychain). It is a follow-up; the computer's sign-in covers people who already use Git.

## What the owner has to do by hand

These steps need an owner of the GitHub organization and cannot be done from code. The code does not
wait for them: until they are done, the button explains what is missing (Studio) or works with the
sign-in the computer has (Desktop).

1. **Desktop**: nothing. A tester signs in with `gh auth login`.
2. **Studio**: when creating the *Graphrt Studio* App for private import (see
   `private-repositories.md`), set the repository permissions to **Contents: Read and write**, **Pull
   requests: Read and write** and **Administration: Read and write**, instead of *Contents: Read-only*
   alone. *Administration* is what lets the App create a repository in an organization; leave it out and
   the wizard offers existing repositories only. If the App already exists, change the permissions on
   its settings page; GitHub then asks each installation (the team's owner) to **accept the new
   permissions**, and until they do the wizard says "connected for reading only".
3. Everything else is the setup of `private-repositories.md` (private key, client id and secret,
   the `STUDIO_GITHUB_APP_*` settings). No new secret.
4. After the App is installed: push one agent to a test organization, then import the repository
   back with *From GitHub* once, as the end-to-end check.

## Decision for the owner

Whether Studio uses one App for import and push (this change) or a read-only App for import plus a
second write App for push. One App is simpler for teams; two Apps keep the "read-only" consent screen
for people who only import. Nothing in the desktop app changes either way.

## Tests

No network and no paid model: `projects/publish/tests.rs` runs the whole flow against a stateful
stand-in of GitHub's REST API (create, empty repository, trees, branches, pull requests, a branch that
moves, refused writes, a refused sign-in, token never in an answer). One live run against a sandbox
repository was not made (no sandbox access in this change); the wire format follows GitHub's REST
documentation.
