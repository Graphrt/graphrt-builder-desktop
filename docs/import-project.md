# Import a Graphrt project from a folder

A project made with the `graphrt` CLI (a `graphrt.yaml`, workflow files, prompt files and its own
plugins) can become an agent: **Home › Agents › Import**.

1. **Folder**: choose the folder that holds `graphrt.yaml`, or a folder with workflow files
   (`.yaml` with a `graph`, in the folder or its `workflows/` folder).
2. **Check**: the app reads the workflow files and shows
   - the **main workflow** (the one no other workflow runs; with several, you pick),
   - the **workflows it runs** (`workflow` nodes, subagents) and the **prompt files** its messages
     read (`prompt_template: [{file: ../rules/x.md}]`),
   - the **plugins** the project brings (folders under `plugins:` of `graphrt.yaml`),
   - the **credentials** it needs, by the names `graphrt run` reads them from
     (`AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_API_KEY`, a workflow's own `env`), and whether each one
     is set up in Connections,
   - every problem in plain words (a missing prompt file, a workflow it runs that has no file, a
     step graphrt Desktop cannot run, a plugin that needs a newer app).
   Nothing is changed and the credential file is not read in this step.
3. **Import**: after you approve the plugins, each one is installed (with its own progress line),
   then the agent is made. Open **Test** to run it.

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

Runs get what `graphrt run` gives: `sys.workflow_dir` (the main workflow's folder, which plugins
read relative paths against) and `sys.run_dir` (the project folder), and the `run` budgets of
`graphrt.yaml` (`timeout_ms`, `max_steps`; `max_tokens_per_run` only lowers the agent's own
limit). `model`, `providers`, `mcp`, `knowledge`, `trust_plugins` and `default_plugins` are not
applied; the check lists them.

## Plugins of a project

A project plugin is not copied: plugins of real projects reach the rest of their project
(`uv run --project ../..`, Python sources next to the plugin folder), so the app runs it from the
project folder. When you approve it, the app records the SHA-256 of every file in the plugin folder
(caches such as `__pycache__` aside). graphrt checks them before every start of the plugin, so a
changed file stops the plugin with "changed since you approved it" until you choose **Reload from
folder › Approve and reload**. Code outside the plugin folder (a `src/` package it imports) is not
covered by that check.

Like plugins installed from a folder in Developer mode, project plugins start untrusted (no
settings or secrets), are never updated from the catalog, and a catalog plugin of the same name is
not replaced. A bare `command` (`uv`, `python3`) is looked up on the app's `PATH` and in
`~/.local/bin`, `~/.cargo/bin`, `/opt/homebrew/bin` and `/usr/local/bin`.

Plugins that prepare their own Python (`environment` in the manifest, graphrt 0.8.1) need a newer
graphrt Desktop; the check says so.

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
