# Import a Graphrt project from a folder, GitHub or a zip

A project made with the `graphrt` CLI (a `graphrt.yaml`, workflow files, prompt files and its own
plugins) can become an agent: **Home › Agents › Import**.

1. **Project**: *From this computer* chooses the folder that holds `graphrt.yaml`, or a folder with
   workflow files (`.yaml` with a `graph`, in the folder or its `workflows/` folder). *From GitHub*
   copies a repository instead (below); its folder then goes through the same steps.
2. **Check**: the app reads the workflow files and shows
   - the **main workflow** (the one no other workflow runs; with several, you pick),
   - the **workflows it runs** (`workflow` nodes, subagents) and the **prompt files** its messages
     read (`prompt_template: [{file: ../rules/x.md}]`),
   - the **plugins** the project brings (folders under `plugins:` of `graphrt.yaml`); a catalog
     plugin the workflows use but the project does not bring (`duckdb`, `pptx-template`, ...) is
     not a problem: the agent's page and its first run ask to install it, like for any agent,
   - the **plugins it needs**: every plugin the workflows use, each with where it comes from
     (comes with the project, installed, will be installed from the catalog when you first test
     it, or not found in the catalog, which stops the import),
   - the **credentials** it needs, by the names `graphrt run` reads them from
     (`AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_API_KEY`, a workflow's own `env`), and whether each one
     is set up in Connections,
   - every problem in plain words (a missing prompt file, a workflow it runs that has no file, a
     step graphrt Desktop cannot run, a plugin that needs a newer app).
   Nothing is changed and the credential file is not read in this step.
3. **Import**: after you approve the plugins, each one is installed (with its own progress line),
   then the agent is made. Open **Test** to run it.

## From GitHub

*From GitHub* takes `https://github.com/owner/repo` (with or without `.git`, `www.` or the scheme),
`owner/repo`, `git@github.com:owner/repo.git`, or a browser link to a branch or folder
(`https://github.com/owner/repo/tree/<branch>/<folder>`, which fills in the options). Optionally a
**branch** (default: the repository's default branch) and a **folder in the repository** where the
project is (default: the top). The fields are checked as you type and again by the app
(`src-tauri/src/projects/github.rs`).

The app runs `git clone --depth 1 --single-branch --no-tags` of `https://github.com/<owner>/<repo>.git`
(always built from the owner and name, never the typed text) into
`<app data>/projects/github/<owner>-<repo>-<time>-<random>`, a new folder each time, so importing a
repository again never changes the copy an earlier agent reads. A failed or refused copy is removed.
A copy that does not become an agent is removed too: when Check cannot read it, when you go back
to choose another project or copy another repository, and when you leave the wizard. Copies left
behind anyway (the app closed in the middle) are removed at a later start once they are a day old.
A copy an agent or an installed plugin reads from is never removed.

- **Private repositories in Graphrt Studio** go through the Graphrt GitHub App (read-only, on the repositories
  the person picks on GitHub; no password, no pasted token): see [private-repositories.md](private-repositories.md).
- **Private repositories in the desktop app** use what the computer already has: Git's credential helpers (macOS
  Keychain, Git Credential Manager, `gh auth setup-git`) and, when the GitHub CLI is installed,
  `gh auth git-credential`. Prompts are off (`GIT_TERMINAL_PROMPT=0`, `credential.interactive=never`,
  `GCM_INTERACTIVE=never`), so a missing sign-in fails at once with "This repository needs a GitHub
  sign-in" instead of waiting. The app never asks for or stores a token.
- **Nothing from the repository runs** while it is copied: `core.hooksPath` points at a folder that
  does not exist, no submodules, Git LFS filters are skipped, only `https` is allowed and
  `core.symlinks=false` writes symbolic links as plain files (so a link cannot make the app read a
  file outside the copy). As with a folder, the project's plugins run only after you approve them in
  the Check step.
- **Errors in plain words**: not a GitHub address, not a branch name, a folder outside the
  repository, Git not installed, repository not found, sign-in needed (GitHub answers the same for a
  private repository and one that does not exist), branch or folder not found, no `graphrt.yaml` or
  workflow file, GitHub not reachable, or a copy that takes over five minutes. Git's last line is
  shown small under the message.

The agent reads its copy like any project folder. To use newer changes from GitHub, import the
project again.

## In Graphrt Studio: a zip or a public GitHub link

The Studio server has no folder of the person to read, so *Import* there has two tabs: *Upload zip*
and *From GitHub*. Both end in the same Check and Import steps; the server unpacks the project into
a new folder of the team's workspace (`<data>/projects/uploaded/` and `<data>/projects/github/`)
and the agent reads that copy before every run. Only people who may build (operators) can use it.

- **Upload zip**: `POST /files`, then `unpack_project_zip`. **From GitHub**: `download_github_project`
  downloads the zip of a **public** repository from `https://github.com/<owner>/<repo>/archive/...`
  (the only host asked; a redirect may only go to `codeload.github.com`; public addresses only, at
  most 100 MB, two minutes) and unpacks it the same way. Private repositories are not supported: the
  page tells people to download the zip from GitHub and upload it. Studio never asks for a token.
- **Safe unpacking** (`src-tauri/src/projects/archive.rs`): every name is checked before anything is
  written. A name with `..`, an absolute path, a drive letter, `:` or NUL refuses the whole archive;
  links and device files are left out (not made, never followed, so one link in a repository does not stop the import); a name used twice (or a file where a folder is needed) refuses
  it; files are made new, without the archive's permissions (nothing becomes executable);
  `__MACOSX/`, `.DS_Store` and `.git/` are left out. Limits: 100 MB zipped, 300 MB unpacked, 100 MB
  per file, 10,000 files, 32 folders deep, counted from what is written, not from the sizes the
  archive declares. A refused archive leaves no folder behind.
- **Nothing from the project runs on the server.** Plugins that come with a project are refused
  ("run only in the Graphrt Desktop app"); `env_file` is dropped (no credential file is read) and
  `plugin_env` is dropped (listed with the settings the app does not apply); `plugins:` and
  `workflows:` of graphrt.yaml must name folders inside the project. Workflow files and prompt files
  already had to stay inside the project folder. The project's steps run like those of any agent.
- **Plugins that work on files get the project folder.** A step of a plugin that reads files only
  from folders its settings list (`duckdb`, `pptx-template`, `excel-csv`, `local-files`, and others
  such as `document-templates` or `whatsapp-web`), in the main workflow or a workflow it runs, gets
  the project folder for reading and its `reports/` folder for saving, as an agent made in the app
  gets its own folder. A folder the team saved in the plugin's settings wins, but saved settings reach
  only a plugin the team trusts (as for every agent). Only a copy the app unpacked (a
  zip or a GitHub link) is used this way, so the folders never reach outside the project; a folder
  a person pointed at in the Desktop app gets none (its `plugin_env` and the plugin's settings apply).
- **The server rewrites the paths** the page sends: the zip must be in the person's own upload
  folder, and the folder handed back to Check, Import and Discard must be inside `<data>/projects`.
- **Cleanup**: a copy that never became an agent is given back when the page is left, and copies
  older than a day that no agent uses are removed at the next start (both copy folders).

## The folder stays the source

The agent remembers its folder. Before every run the app reads the folder again; when a workflow,
a prompt file or `graphrt.yaml` changed, the new files are saved as a new agent version first
("Updated from the project folder"), then the run starts. So editing `rules/*.md` in the folder is
enough: the next run uses it, and the version history shows when it changed. **Reload from folder**
on the agent's Steps tab does the same at once.

Each version keeps a copy of what it ran (the main workflow with its prompt files read in, and the
workflows it runs), so a paused run resumes on exactly what it started with. An edit made in the app
is kept until a file in the folder changes; the folder then wins. If the folder is moved or deleted,
the next run says so.

**SQL files and lookup tables.** A `duckdb.query` step that names a `.sql` file (`file: metrics/x.sql`,
also in `queries`) is saved with the SQL text in place of the file name (`sql:`), the same way
prompt files are read in, so editing one `.sql` file is a new version, Undo brings the old SQL
back, and a paused run resumes on the SQL it started with. The file is looked up from the folder
of the nearest `graphrt.yaml` (the plugin's own rule). A step that already has `sql:` is left as
it is. Fixed lookup tables (`tables: {markets: config/markets.csv}`) stay files the plugin reads
from the folder at run time, but their content is part of the fingerprint, so editing one is a new
version too (the version does not keep a copy of the table). Data files outside a `config/` folder
(`data/sales.csv`, what the agent reads each month) are not part of it.

**Online.** The saved workflow goes online with its SQL and rules in it. A lookup table file does
not: `graphrt serve` does not unpack the files of an agent file or set `sys.workflow_dir`
(checked with the graphrt 0.12.1 tools: a bundle with `file:`, with `config/*.csv` and with the
folder as `--include` assets all fail with `not_found` unless the folder itself is on the server).
The deploy checklist therefore says so in plain words and refuses, while the agent keeps working
on this computer. This stays until graphrt's `serve` brings the files along.

Runs get what `graphrt run` gives: `sys.workflow_dir` (the main workflow's folder, which plugins
read relative paths against) and `sys.run_dir` (the project folder), and the `run` budgets of
`graphrt.yaml` (`timeout_ms`, `max_steps`; `max_tokens_per_run` only lowers the agent's own
limit).

## Letting the builder change the folder

A chat change to an imported agent stays in the app by default (the folder is yours, and it wins when a
file in it changes). On the agent's page, **Let the builder change the files in this folder** writes
chat changes (and Undo and Redo) into the project instead:

- a SQL or instruction file the workflow reads (`file:`) gets the new text in that same file, and the
  workflow keeps naming it; a file whose text did not change is not touched (comments in it stay);
- the workflow file is rewritten only when something else changed (a step added, a setting changed),
  and comments in a rewritten workflow file are not kept;
- nothing is created or removed, a file no step reads any more stays, and a file named outside the
  project folder is refused;
- if a file of the folder changes while the builder works, the folder is left as it is, the change is
  saved in the app as a version and the reply says so.

The reply names the files the change touched. Without the tick the reply says once that the change is
saved in the app only.

## Settings of graphrt.yaml

| Setting | In the app |
| --- | --- |
| `plugins` | The project's plugins, installed from their folder (below). |
| `env_file` (also `{path, optional}`) | Offered as **Use this file** for the credentials (below). |
| `workflows` | Where the workflow files are looked for. |
| `run.timeout_ms`, `run.max_steps`, `run.max_tokens_per_run` | Applied to every run. |
| `plugin_env` | Settings of plugins for this project's runs, by plugin name (`./` and `../` items against the folder of `graphrt.yaml`). They win over the plugin's settings in Connections for these runs only and are never stored in the app; a setting given here is not asked for. A name the plugin does not ask for (`permissions.env`) stops the run. Read from the folder at every run. |
| `model: provider/name` | Applied to every AI step (`llm`, `agent`, classifiers), like `graphrt run --model`, when the provider is one the app connects (OpenAI, Anthropic, Gemini, DeepSeek, Azure OpenAI, Ollama). Otherwise listed as not used. The check shows the model and asks for its credential. |
| `providers` | Not used: a custom providers file (base URLs, prices) would let a project send prompts to an address the person never connected. The app uses the AI services of Connections. |
| `mcp` | Not used: MCP servers are added in Connections › MCP servers, where they are signed in and approved. |
| `knowledge` | Not used: knowledge bases are made in Knowledge. |
| `trust_plugins` | Not used: project plugins stay untrusted until the person trusts one on its page. |
| `default_plugins` | Not used: the app always loads its installed plugins. |
| `run.max_cost_per_run` | Not used: set a spending limit on the agent instead. |

The check lists every setting it does not use, with this reason.

## Plugins of a project

A project plugin is not copied: plugins of real projects reach the rest of their project
(`uv run --project ../..`, Python sources next to the plugin folder), so the app runs it from the
project folder. When you approve it, the app records the SHA-256 of every file in the plugin folder
(caches such as `__pycache__` aside). graphrt checks them before every start of the plugin, so a
changed file stops the plugin with "changed since you approved it" until you choose **Reload from
folder › Approve and reload**. For a plugin with a Python `environment` the approval also covers
the code it runs from outside its folder: the lockfile (with the `pyproject.toml` beside a
`uv.lock`) and every file under `python_path` (such as `../../src`). graphrt only pins files inside
the plugin folder, so the app checks those itself when plugins load and before every run.

Like plugins installed from a folder in Developer mode, project plugins start untrusted (no
settings or secrets), are never updated from the catalog, and a catalog plugin of the same name is
not replaced. A bare `command` (`uv`, `python3`) is looked up on the app's `PATH` and in
`~/.local/bin`, `~/.cargo/bin`, `/opt/homebrew/bin` and `/usr/local/bin`.

### Python environments

A plugin can declare the Python it needs (`environment` in the manifest, graphrt#233/#239):

```json
"command": "python", "args": ["-u", "plugin.py"],
"environment": { "python": "3.12.13", "lockfile": "../../uv.lock", "python_path": ["../../src"] }
```

The import shows "Runs with python 3.12.13" and prepares it as its own progress line before the
plugin is installed: graphrt's pinned `uv` downloads the Python build and installs the locked
packages (hashes required, wheels only). Everything is kept in the app's data folder
(`<app data>/runtimes`: uv, Python builds, the package cache, one environment per Python version and
lockfile content), so the first import takes a few minutes and later ones seconds. Plugins load
without downloading: a plugin whose environment is missing (the folder was cleared, the lockfile
changed) says so, and **Reload from folder › Approve and reload** prepares it again. `GRAPHRT_UV`
names a `uv` to use instead of the pinned one (needed where graphrt pins none, such as Windows).

## Credentials

Model keys go to **Connections › AI models**, a workflow's own `env` values to **Connections ›
Secrets**, kept in the system's credential store. When `graphrt.yaml` names an `env_file` you can
choose **Use this file** instead, after ticking that the app may read it: the app reads it once
and keeps only the values the project needs that are not set up yet. The file is not copied, and
values are never shown, logged or stored in the database. Like `graphrt run`, a file other users
can read is refused (`chmod 600`). An Azure OpenAI endpoint and key are checked with Azure first,
like the Connect button does.

## Later: GitHub

Importing from a GitHub repository is another way to get the folder (clone, then the same steps);
nothing after "which folder" changes.

## Agents the builder makes with files

An agent the builder makes from a request is one document, unless it has something worth a file:
a SQL query of more than 6 lines, or an instruction for the model of more than 300 characters (or
8 lines). Then the builder also keeps a project folder for it at `<app data>/projects/built/<agent id>/`,
in the layout of a folder Import reads:

```text
graphrt.yaml
workflows/<name>.yaml      the steps; prompt files are named ../rules/<file>.md
metrics/<name>.sql         long queries
rules/<step>-<role>.md     instructions and style rules for the model
```

A report agent (one with a SQL step) gets a folder even when only one instruction is long; a
greeting agent or a chatbot with one long persona stays one document. `hash_columns`, `columns`,
`forbid` and `require` rules and inputs always stay in the workflow.

The Source tab then lists the files of the current version (read only). The agent's saved document
stays complete (the files are read into it, like an imported project), so versions, paused runs and
putting it online work as for any agent. The folder follows the agent: a chat change and Restore
(Undo and Redo) write the new version to the folder at once, a version saved in the Nodes view is
written before the next run, and a file edited in the folder becomes a new version ("Updated from
the project folder"; the folder wins when both changed). Runs keep the agent's
own workspace for the files they read and write. An agent whose folder was removed still runs from
its saved version.

### Edit, export, split and the versions kept

- **Edit in the Source tab**: a SQL or instruction file can be changed there (Edit, then Save as a
  new version). The save is refused when the agent moved on since the file was opened, when the file's
  text is not the one that was opened (a hash is sent back), while the builder is changing the agent,
  for an empty or too large file, and when graphrt cannot compile the new document. The workflow file
  and the project's own files are read only. The project folder is written at once; if a file in it
  changed on disk meanwhile, it is left and the reply says so.
- **Export**: *Export project (zip)* writes the project as a zip (one folder named after the agent) that
  Import reads again. It holds the workflow, the SQL and instruction files, `graphrt.yaml` and a README,
  never example data. The page says in one sentence that the SQL may name clients.
- **Push to GitHub**: the button next to Export puts the same files in a GitHub repository (new, or an existing one through a pull request) and remembers where; see `docs/push-to-github.md`.
- **Split an older agent**: for an agent that is one document, "split it into files" (or "pecah jadi
  berkas") in the chat makes the project folder, without a model and without a new version (the document
  does not change). "Put it back in one document" (or "jadikan satu dokumen lagi") takes the folder
  away again. A message of more than 14 words is a change for the model, never one of these.
- **Versions kept**: an agent keeps its newest 100 versions and its first. A version a release, a
  chatbot's settings, the online copy or a running or paused run still needs is never deleted, nor is
  the one Undo goes to (it is the version before the current one).
- **Graphrt Studio roles**: `list_agent_files` and `read_agent_file` are for viewers. `save_project_file`
  changes the agent and `export_agent_project` writes a file on the server, so both are for operators
  and owners (the page hides the buttons from a viewer; the server must refuse them too). `github_push_status`, `github_push_repositories`, `github_push_preview` and `github_push_run` are operator commands as well.

### Changing such an agent in the chat

The model is shown and answers with one document, as for any agent, so the builder's prompt does
not depend on the folder. The app then works out which files the change touched: the summary of the
version, the reply (`Files changed: metrics/a.sql (changed)`) and `RevisionResult.changed_files`
name them, and a sentence of the reply that names a file the change did not touch, or says a file
changed when none did, is replaced by what is so. A file edited by hand since the last look is read
first as a version of its own, so the change starts from what the folder says. When a file of the
folder changes while the builder works, the folder is left as the person had it, the change is saved
as a version and the reply says so. A project whose document is larger than 120 KB is not sent to the
model: the reply points to the project folder instead.
