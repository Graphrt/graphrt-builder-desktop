# Changelog

All notable changes to Graphrt Desktop are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor
releases may contain breaking changes; they are called out under **Changed**.
Release dates are the dates of the GitHub Releases (UTC). Numbers in brackets
are pull requests in this repository; `graphrt#N` points to the Graphrt runtime.

## [Unreleased]

### Security

- **D-Bus library updated.** zbus, which the app uses on Linux for notifications and the check for an already running copy, had a flaw that could stop it from answering calls (RUSTSEC-2026-0752, published 31 December 2026). The app now uses zbus 5.19.3 and 6.12.0, which fix it.

### Added

- **Claude Code reads pictures.** An **Ask a model** step with images turned on can now use Claude Code on this computer, also with structured output. The pictures go to Claude Code inside the prompt: it still gets no tool, no file and no command. It takes JPEG, PNG, GIF and WebP, about 6.8 MB per call, and needs a Claude Code version with `--input-format`. The other AI tools on this computer still refuse images.
- **Use your Claude plan when Claude Code is set to a gateway.** When Claude Code's own settings send its calls to a gateway and a Claude plan is signed in too, its card in Connections says so and offers **Use my Claude plan, not the gateway set in Claude Code** (Indonesian "Pakai paket Claude saya, bukan gateway yang diatur di Claude Code"). It is off until you turn it on, applies only to calls this app starts, and leaves Claude Code's settings file alone.

### Fixed

- **The ids of your agents stay whole in guarded steps.** A step that stops on personal data (`pii_guard: block`) has phone and card numbers taken out of its text when the builder writes it. An agent or knowledge base whose random id held many digits was cut the same way, so the step could not find it and the draft was refused now and then. Real numbers, also next to an id, are still left out.
- **A reached Claude limit is never taken for an answer.** The newer wordings (session, weekly and spend limit) are recognised as a limit of your plan, and a limit, sign-in or credit failure fails the step even when Claude Code's last message calls it a success. The error says in your language that the plan's limit is reached, the tool is not signed in, the gateway has no credit left, or the picture cannot be used.

## [0.4.16] - 2026-12-30

On Ubuntu 26.04 "Restart to update" now opens graphrt again after the update is installed. The update to 0.4.16 itself still closes the window there when it starts from 0.4.15 or older, because the old version starts the new one: the update is installed, open graphrt once by hand, and later updates open it again by themselves. The D-Bus libraries the app uses on Linux are updated for two security advisories, and some texts about costs, error messages and Indonesian words are corrected.

### Security

- **D-Bus libraries updated.** zbus and zvariant, which the app uses to talk to the desktop (notifications on Linux and the check for an already running copy), had two known flaws (RUSTSEC-2026-0740 and RUSTSEC-2026-0741, published 29 December 2026). The app now uses zbus 5.19.2 and 6.10.0 and zvariant 5.15.2, which fix them.

### Fixed

- **"Restart to update" opens graphrt again on Ubuntu 26.04.** After the update was installed, the Linux AppImage closed and never opened again: the new copy was started with everything the old AppImage had set up for itself, and its start script (`/usr/bin/env bash`) then loaded the old copy's bundled libsystemd, which the newer `/usr/bin/env` of Ubuntu 26.04 cannot use (``version `LIBSYSTEMD_254' not found``). The new copy now starts with the computer's own environment, as the other programs graphrt starts for you (the file manager, Node.js, the AI tools on this computer) already do, with the same command line arguments, on X11 and Wayland. It gets none of the old copy's open files, so the old version's mount and the disk space of the replaced file are freed when the old copy quits (before, they stayed until the new copy was quit). It waits until the old copy has quit before it takes over, so it does not hand its window to the copy that is closing. During the 3 seconds in which the old copy checks that the new one started, no scheduled run starts; the new copy runs what fell due. If the new copy stops right after it started, graphrt stays open and says that the update is installed and to quit graphrt and open it again, with a **Quit graphrt** button for desktops that show no tray icon, instead of leaving you with no window. Windows and macOS restart as before (macOS through LaunchServices), and so does a Linux install from the .deb or .rpm. **Updating to this version from 0.4.15 or older on Ubuntu 26.04 still ends with a closed window**, because the old version starts the new one: the update is installed, open graphrt again yourself. From this version on, updates open graphrt again by themselves.
- **The original message under a run error shows only the provider's words.** For a step on a model that was shut down, the "Original message" box (Indonesian "Pesan asli") repeated the app's own English sentence, which the explanation above it already says in your language. It now shows only what OpenAI, Anthropic, Google or DeepSeek answered, and nothing when the provider was never asked (a model without a price under a money limit). Runs stored by 0.4.15 show the part of their sentence after "said:", without the "bad request" label.
- **A model that does not exist is no longer called a "bad request".** OpenAI answers a model it does not know with 404 "The model … does not exist", which the runtime labels "bad request" (and the run stores as "model_bad_request: bad request: …"). The original message under the run error, the error in the fix card and on the result page of the run, the line of a partly finished run, the run list, the failed step's card in the Nodes view, the notification about a failed or partly finished run, and the stored sentence of a shut down model now quote the provider's words without these labels. The technical details of a failed run keep the runtime's own text. The runtime still files such an answer under the same error kind, so the explanation stays "The AI model could not handle this request".
- **The builder's model picker shows the model the builder really uses.** After the closing day of your saved default model (gpt-4o-mini on 14 January 2027), the builder works with the suggested model (gpt-5.4-mini), but the picker at the top of the builder and on the New agent page still showed the saved one. They now show the model in use. Your saved default stays as it is until you pick another model or click the switch in the note.
- **A run on a model without a known price no longer shows "about $0.00".** The app knows no price for DeepSeek and for an Azure OpenAI deployment, and counted their runs as free. The Spending card of the run now says the cost is not known and names the model, also when the AI step failed or the run stopped at a token limit or time limit before the step finished (its tokens, which the runtime reports only in the run's total, now count at the price of its model or of a backup model that answered, or make the cost unknown). When a run used models with a known price and models without one, it shows the known part as a part ("about $0.0031 plus deepseek-flash, whose price is not known"), not as the whole cost. A replay, which calls no AI model, shows that it cost nothing. The spending limit of an agent on such a model now says that the app has no price for it, that with a money limit its runs stop before the AI model is called, and to set a token limit instead.
- **Indonesian words in the builder.** The builder's first card said "2 steps · 0 approvals" in Indonesian; it now says "2 langkah · 0 persetujuan", as the rest of the app. The note about a shut down default model says "Builder memakai …" (was "Build ini memakai …"), the build mode cost and the build spend question say "pembuatan agent" instead of "build" and "kamu" instead of "Anda", the Azure OpenAI and Bedrock hints say "langkah", and the step details and the run bar count loop rounds and items as "putaran" and "butir".

## [0.4.15] - 2026-12-29

OpenAI shuts down gpt-4o-mini, gpt-4o, gpt-4.1 and gpt-4.1-mini on 14 January 2027. gpt-4o-mini was the model the app picked for an OpenAI key, also for the builder. DeepSeek already retired deepseek-chat, the model the app picked for a DeepSeek key, on 24 July 2026. Hosted Graphrt Studio runs older code and gets these changes when its server is updated. Until then it still suggests gpt-4o-mini and deepseek-chat and shows no note. A team moves its default model and its agents off the OpenAI models above by hand before 14 January 2027, and off deepseek-chat and deepseek-reasoner now.

### Changed

- **Trying cheaper models: no step sends or saves anything.** In **Try them on this run** only the AI model that is tried is really called. Every other step uses what the recorded run got, or does not run: plugin steps, web requests, code, documents, Knowledge search, tools and MCP tools, other agents used as tools, helper agents, chat and notification output and files in the agent's folder. Notes in the agent's memory are read as they are now and go to the AI provider with the instructions, and no note is saved. Up to 0.4.14 a step whose input changed because the cheaper model wrote something else ran for real, so an agent could send up to three real messages with the new text, and helper agents always ran for real with their own AI provider and memory. Now the test of that model stops at such a step, without trying it again, without an error path of the agent and without handing it to the model as a tool error. A step that waits for your approval and a helper agent stop it the same way. The result says for each model in plain words how far it came, for example "The test of gpt-4o-mini stopped at the step “Send offer”, because the recording does not have what that step needed. This usually means that the model wrote something else or went another way than in the recorded run. No step sent or saved anything.". A step of any kind that fails in the test, also in a loop that goes on or on an error path, and did not fail for the same loop item in the recorded run means the model is not compared and never advised, and so does a test that a limit stopped before its end. Otherwise the answers it gave up to there are still sent to Graphrt for the comparison, as the question before the test says. The question says this in English and Indonesian instead of the warnings about real sends and helper agents, and `docs/privacy.md` says the same. On Graphrt Credit the test first asks for the price of the tried model, as a run does, so an agent with a money limit per run no longer stops at its first AI step with a missing price. (#596)
- **New default model for an OpenAI key: gpt-5.4-mini.** A new install, the Welcome screen and Connections now suggest gpt-5.4-mini (was gpt-4o-mini), and the builder uses it. It costs more: US$0.75 per million tokens read and US$4.50 per million written (gpt-4o-mini: US$0.15 and US$0.60). A default you saved yourself stays as it is until you change it.
- **Prices brought up to date.** The prices the spending limit and the build spend count with were read again from OpenAI, Anthropic and Google on 29 December 2026: gpt-5.4 and gpt-5.4-mini, gpt-6-luna, Claude Sonnet 5.6, Opus 5.6 and Opus 4.8 are added (also to the build spend, with a test that every model the app suggests has its own price there). Models that are already shut down keep their last price, so past runs keep their cost, and a dated name (`gpt-4o-mini-2024-07-18`, `claude-haiku-4-5-20251001`) costs what its model costs: a run, an online copy and the spending card all price the exact name an agent uses, so a money limit counts it here and online. A fine-tuned OpenAI model (`ft:...`) has no price in the app, because OpenAI bills it at its own rate. gemini-2.5-flash and gemini-2.5-pro now count at the price of the models Google answers them with since 1 December 2026 (gemini-3.5-flash-lite and gemini-3.8-flash); a run before that day keeps the old price. Gemini 3.8 Flash counts at its price from 1 January 2027.
- **Gemini CLI says what it needs.** Since 18 June 2026 Google lets Gemini CLI work only with a Gemini Code Assist Standard or Enterprise licence, or a paid Gemini API or Vertex AI key, not with a free Google account, Google AI Pro or Ultra. The Welcome screen says it found Gemini CLI and what that needs (it no longer says it found a licence or a key, which the app cannot see) and does not recommend it when it is the only thing found. Connections and the sign-in message say the same.
- **Each request goes with only the settings its model takes.** The app knows, from the vendors' own pages, what some models refuse: Claude 4.7 and later take no temperature, top_p, top_k or fixed thinking budget, Claude Opus and Sonnet 5.5 and 5.6, Fable and Mythos 5 and later do not let thinking be turned off, Claude Opus and Sonnet 5.5 and 5.6 cannot be made to call a tool, and Claude after 4.5 takes no prompt that ends with an Assistant message. gpt-5.4, gpt-5.4-mini, gpt-5.4-nano, gpt-5.5, the gpt-5.6 models, gpt-6-sol and gpt-6-luna take tools in Chat Completions only without reasoning, gpt-5.4 and gpt-5.4-mini do not know the reasoning level `minimal`, and gpt-5.4, gpt-5.4-mini, gpt-6-luna and gpt-6-sol take a temperature only without reasoning. Every request to OpenAI, Anthropic, Gemini or DeepSeek with your own key on this computer is fitted to that (for DeepSeek see Fixed below), also for a backup model, the builder and the quality checks. A saved agent stays as you or the builder wrote it. The copy that goes online is fitted the same way, and the check before it goes online lists what changes there and what a model online refuses that nothing could fit. An online chatbot on a model that refuses a temperature skips the second look of its reply check, which asks with temperature 0.

### Added

- **Notes about models that are shut down.** The app knows which models OpenAI, Anthropic, Google and DeepSeek shut down or will shut down by 26 February 2027 (Azure OpenAI, Amazon Bedrock and Graphrt Credit keep their own dates and are left alone). When your default model is one of them, Connections and the builder say so, with the date, both prices and one click to switch. After the date the builder goes on with the suggested model and says so.
- **Switch an agent off a closing model in one click.** An agent that uses such a model in any step (also its backups, its memory and its summaries) shows a note with the model, the date, what that does in each place (a step stops with an error, a backup can no longer step in, new notes are still saved but no longer added to the memory graph, long conversations are shortened without a summary), the suggested model and both prices. One button moves every one of them as a new version, which you can restore. The question before it lists each setting that changes for the new models (one they do not take, or thinking turned off where the old model did not think), a step left on its model because its prompt ends with an Assistant message, and a step whose output limit now also covers the new model's thinking. Nothing changes without your click, and while the builder is changing the agent the app refuses the switch and asks you to try again after it. For an imported project the switch also writes the main workflow file when you let the app change the folder, and otherwise says which files to change (the main workflow, each project workflow on such a model, or the model line of graphrt.yaml). Helper agents on such a model are named with a link to each. For an agent that is online, the note leads through testing and releasing the new version, then updating the online copy, and it stays while the version online still uses such a model. A schedule on this computer uses the new version from its next run.
- **gpt-6-luna and the other OpenAI models above work with tools however they are picked.** OpenAI takes tools on them only when the request asks for no reasoning, and several of them reason by default. The builder, its plan and every run on this computer now ask for that where it is needed, and so does the online copy.

### Fixed

- **A DeepSeek key works again.** DeepSeek retired deepseek-chat and deepseek-reasoner on 24 July 2026, but the app still suggested deepseek-chat, so a person with only a DeepSeek key could not build or run an agent, and the error did not say why. This was already so in 0.4.14 and earlier. The app now suggests deepseek-flash, and both old names are on the list of shut down models: the agent note, the one-click switch to deepseek-flash and the run error name DeepSeek and the date. A step that was on deepseek-chat, which did not think, gets thinking turned off by the switch, so it works as before, and the switch dialog says so. A step that was on deepseek-reasoner keeps thinking. deepseek-flash thinks by default, and with tools DeepSeek wants the thinking of every earlier turn sent back, which the runtime does not do: a request with tools to deepseek-flash or deepseek-v4-pro now goes with thinking off, on this computer and in the online copy. The builder, the quality judges, skills and heal ask deepseek-flash without thinking, as they did deepseek-chat (the check of a new agent against the request runs only on Graphrt Credit, not on DeepSeek). The check of a chatbot's reply asks the reply's model in a few dozen tokens, so a chatbot on deepseek-flash replies and is checked without thinking, unless its step sets thinking itself. The builder's first example no longer sets an output limit of 400 tokens, which a model that thinks spends before it answers. DeepSeek takes no JSON schema for a structured answer: on this computer such a step and the judges ask for JSON with the schema in the prompt. Online this still does not work: DeepSeek refuses the schema there, so the check before an agent goes online now blocks such a step and says what to do (another model for that step, or keep the agent on this computer), an update is refused with the same sentence, and so is the agent file for an own server. The thinking setting of a DeepSeek step is no longer sent to an OpenAI or Azure OpenAI backup on this computer; online such a backup is named in the switch dialog and the online check, and a chatbot reply with such a backup is not checked by the model there. A step moved by hand from DeepSeek to OpenAI or Azure OpenAI loses that setting in the step editor and in the online copy. A backup moved from deepseek-chat now thinks, and the dialog says so, unless the step has tools, where this computer turns its thinking off. The builder chat now takes pictures with deepseek-flash, which sees them (deepseek-v4-pro does not). The app knows no DeepSeek price, so the note says the price is not known.
- **Resuming a run after its plugin dropped a step says what happened.** When the installed version of a plugin no longer has a step a paused run uses (it was updated while the run waited), answering the run said "this agent needs plugins that are not installed", although the plugin is installed. It now names the plugin, its version and the step, in the app's language, and says the run stays paused: stop it, or install a version that has the step. A plugin that really is not installed keeps the old message.
- **A run left waiting for more than 7 days no longer stops automatic plugin updates.** A paused run (for example one waiting at an approval step without a time limit) held every automatic plugin update, security fixes included, for as long as it waited. A paused run keeps nothing of its plugins: when it resumes, in the same app session or after a restart, its steps still to run use the plugins installed then. So now only a run that is working, or that paused less than 7 days ago, holds the updates; a run paused longer, or whose pause time cannot be read, does not.
- **A run on a shut down model says why.** A step whose model its maker shut down used to stop with "The AI model could not handle this request. Try again". It now says which model was shut down and when, and to switch to the suggested model, in English and Indonesian, on the run screens and on the page of a failed run, also for a step inside a loop, a closed backup that was asked when the main model was down, a step of a project workflow (with the workflow file to change), a helper agent's step (at the helper's line, with its name), and a step with a money limit whose model has no price any more. An agent used as a step of another one still shows the provider's words. The app decides this from its list and the date, not from the provider's words, and never blames a closed memory or summary model, which does not stop a step.

## [0.4.14] - 2026-12-29

Estimating the cost of a run no longer sends its recording, and trying cheaper models asks you first.

### Security

- **Estimate the cost sends only model names and the size of each call.** In versions 0.4.6 to 0.4.13 it sent the whole recording of the newest recorded run to the Graphrt router (`api.graphrt.com`): the instructions, the answers, what the tools gave back and the text of documents, with known secrets removed, and the screen did not say so. Now it sends per model call only the model name, the output limit and the token counts, or for a call without token counts a filler of the same length, and no step names. The card says this before you press the button. (#591)
- **Finding cheaper models sends only model names and sizes, and asks before any text of the run is sent.** In versions 0.4.6 to 0.4.13 **See which cheaper models to try** sent the whole recording as well, and **Try them on this run** sent the whole recording again with the recordings of every model tried. Now finding the models sends the same names and sizes as the estimate. Before the test runs, a question says every time what is sent and to whom, and nothing runs or is sent until you agree (the app refuses the test without that answer). It says that steps which send or save can run for real again, that helper agents always run for real with their own AI provider, that other agents and services the agent uses can get data too, as in any run, and that the test of a model ends when the agent stops to ask you. The cost is an estimate without the other agents it uses. The test no longer uses the backup models of a step and saves no notes to the agent's memory. After the test, only what the comparison reads is sent: the AI answers, the tools the AI asked for with what it filled in, the step names, the model names, and the token counts or the size of the call when there are none. Saved secrets are taken out of the joined answers once more. (#591)
- **Repairs and other text the app writes no longer go to the plugin search on `plugins.graphrt.com`.** Versions 0.3.4 to 0.4.13 sent the saved description of the agent with every chat change, and a message the app put in the chat box, which can quote an error. From 0.4.4 the repair after a failed test run sent up to 300 characters of its request, which holds the error of the run and can quote a file name, a column or a value from your data. From 0.4.10 the check of a step that calls a web service without a plugin also sent the step title the AI wrote and the name of the host. Now the search gets the description on New agent (typed by you or filled in from a template you picked), your answer to a question before the build, and a chat message you typed, without the saved description of the agent. Keys and passwords it recognizes are taken out first. Repairs, a step or member added with a button, and a message the app put in the chat box (**Fix it in chat** and the like) are matched on this computer. (#591)
- **Settings, the first tour, the Knowledge page, the Ollama screens, the cost card and `docs/privacy.md` say what is sent and where**, in English and Indonesian. They no longer say that a recording, a knowledge base or everything stays on this computer, and they name where hosted Graphrt Studio runs: on servers Graphrt runs for the team. `docs/privacy.md` also names updates and downloads, Knowledge, the search box of the Plugins page, team sharing and the router as places that get data. These fixes are in the desktop app. Hosted Graphrt Studio gets them when its server is updated, and installed versions up to 0.4.13 keep the old behaviour until they are updated. (#591)

### Added

- **Report a problem.** A button in the sidebar above Settings, in **Settings > About**, on the error screen, on a failed run and in the notice after a crash opens the report form of the Graphrt console in your browser. The app version, the system and the screen go along in the link, never agent names, prompts, files or keys. Without a Graphrt account you can send the same lines by email, without internet you can copy them, and a public GitHub issue is the last choice. The app does not send the report itself: you read it and send it. Hosted Graphrt Studio gets the button when its server is updated, and there the form opens with only the screen. Until then a Studio member can open https://console.graphrt.com/report directly and sign in with a Graphrt account. (#587)

### Fixed

- **A version picked from the Versions list is installed with its own permissions.** Pressing **Use** on a version used to approve only what the installed or current version asks for, so a beta that asks for more (for example Google Sheets, Notion or HubSpot) was always refused with "asks for more than you approved" and the screen never said what was missing. Now the app first downloads and checks that version without installing it, then asks once. For a plugin that is not installed yet it lists everything the version asks for, internet access included. For one that asks for more it shows what is new and the full list. For one that asks for nothing new it asks shortly if you want to use it instead. What is shown is what the checked package asks for, also when its catalog entry lists less. The same holds for **Install** and **Update**, also on Connect WhatsApp and Record a browser task: when the package asks for more than the catalog listed, you see everything it asks for and can agree, instead of a refusal. Nothing beyond what you agreed to is ever installed. (#594)
- **The install guide names the right FUSE package for the AppImage.** The AppImage runtime has FUSE 3 built in and needs the `fusermount3` program from the package `fuse3`, not `libfuse2`. (#591)
- **The run result of an agent on Graphrt Credit shows its cost and when the money limit stopped it.** The spending part of a run's result said $0.00 for every Graphrt Credit step; it now counts the router's price, and says the cost is unknown when the app has no price for the model (for example an older run after the app restarted), never $0.00. A run that the money limit stopped before a model call ("the run's budget does not afford another call to ..."), at a cut answer, an image or an embedding now shows the limit as reached. The limit itself already stopped such runs; only what the result showed was wrong. (#588)
- **An imported project whose agent was given a file before still gets its project folder.** When a person gave such an agent a file for a run before its workspace became the project folder, that workspace held only `uploads/` and was never linked, so plugins that read the project folder kept failing (for example `render_pdf` with "Set DOCUMENT_TEMPLATES_INPUT_DIRS") until the project was imported again. The given files now move to `uploads/` of the project copy under the same names, so saved run inputs and chat attachments still open them. Nothing moves, and a warning names the agent, when a run of the agent is going, when the project's `uploads/` already has a file of the same name, or when `uploads/` holds a link or a folder; a move that fails half way puts every file back. (#588)
- **An imported project can make PDFs with `document-templates` (Graphrt Desktop and Studio).** A project from a zip or a GitHub link (the main workflow or a workflow it runs) now gets the same folders as an agent made in the app for every plugin that reads files only from folders its settings list, not only `duckdb`, `pptx-template`, `excel-csv` and `local-files`: the project folder for reading and its `reports/` for saving. `render_pdf` no longer stops with "Set DOCUMENT_TEMPLATES_INPUT_DIRS". The folders stay inside the project, Studio still drops a project's `plugin_env`, and a folder a person pointed at gets none, as before. (#583)

## [0.4.13] - 2026-12-25

The app and Put it online run graphrt 2.1.1 (was 1.1.0). It fixes a security problem in the JavaScript engine of code steps, so everybody should update. Agents you already put online keep the old graphrt until you publish them again.

### Security

- **JavaScript code steps run on a fixed engine.** The JavaScript engine in graphrt before 2.1.1 had memory bugs that a code step could reach with ordinary JavaScript, and that could let it break out of its sandbox (RUSTSEC-2026-0709). The app now runs code steps with graphrt 2.1.1. **An agent that is already online still runs the old engine: open it and publish it again** (Put it online downloads the graphrt 2.1.1 tools for that).

### Added

- **An agent step asks before a tool changes data.** Until now an agent step only stopped for a person before a tool that sends something (an email, a message) or pays. Now a tool that changes a record, a file or a setting waits for your yes as well: plugin tools that say they write, and the tools of an MCP server that are not read-only (by the server's approval policy, for each call). This holds for test runs, saved agents, scheduled runs, and copies you put online again. A tool you allowed yourself, a step that decides on its own, or an approval step before it keeps working as before (#565, #566, #569).
- **Limits for each agent step.** The builder gives every agent step it makes a safe set of limits: at most 8 rounds, 4 tool calls per round, 24 tool calls in total and 200,000 tokens. When a limit is reached the step gives one last answer without tools and ends; it does not fail. The step's card shows the limits, with a note when you set them above the safe ones (#565, #571).
- **Personal data guard on agent steps.** An agent step that works with customer data, or the agent of a chatbot, warns when the model sees personal data; other agent steps block it (#565).
- **Agent step card.** Clicking an agent step in the builder opens one card that says in plain words which tools it may use, its limits, what it asks you first and how it treats personal data. A run shows which tools the step used, in order, which did not work, why it stopped, and a note when the model saw personal data (#568).
- **Tests understand agent steps.** A test run says no to a tool that would ask first (so nothing is sent or changed), goes on, and shows the call as something the agent would have done, instead of stopping paused. The full trial and the check against your request count a step that stopped at its limit as not finished (#567).
- **A change in the chat is checked against earlier runs.** After you change the steps in the chat, the last two good runs of the agent that were kept as recordings are played again with the new steps, without calling a model or a tool. The chat says which step now fails, how many runs still finish, and which could not be followed to the end (#572).
- **Graphrt Studio: an agent that writes with Graphrt Credit can be published as an API**, paid from the team's wallet, with the money limit per run counted in Graphrt Credit prices. The check blocks the publish while the router has no price for a model. The desktop app keeps Graphrt Credit on this computer, as before (#573).

### Changed

- **A tidier sidebar** (desktop app and Graphrt Studio) (#584). The top (New agent, the bell, the main menu) and the bottom (runner status, Settings, the team) always stay in view; only the list of agents scrolls, so a long list no longer pushes New agent or Settings away. Agents are listed newest change first, with a short age (12m, 5h, 3d). Copies of one agent that you kept under names like `-old`, `-v9-old`, `copy` or a date are folded into one row with a count once there are 3 of them; open it to see each copy, the original is called "Main". From 9 agents on there is a search box (Escape clears it). Long names are shortened in the middle so the start and the end both show, and past 30 agents a link leads to Home, which lists them all. Status dots differ by shape as well as colour: a filled dot is running, a ring is ready but not running. The bell shows a red dot instead of a number. "No model connected" gets a line of its own with Add one. In Graphrt Studio, switching team and signing out are one menu on the team row.
- **graphrt 2.1.1 in the app and in Put it online** (was 1.1.0) (#571, #574, #582).
- **Web request steps name their errors more precisely.** A request that connects but gets no answer now fails as `timeout_no_response`, with a message that says the site may be blocking the server, instead of a long technical error. Other network failures are `dns`, `connection_refused`, `connect_timeout` (these three were `connection`) and `timeout` (the answer stopped arriving). Each message ends with the original technical error. **An agent with an "on error" branch that checks for `connection`, or for the text of such an error, must be changed to the new names.**
- **JavaScript code steps: engine errors can no longer be caught.** When a code step runs out of memory, makes a string too long (for example by doubling it again and again), or throws an `InternalError`, its own `try`/`catch` no longer gets the error: the step fails (as "out of memory", or with the error message without the `InternalError:` in front). A code step that relied on catching these must be changed. A too long `"x".repeat(...)` now says "string too long" (was "invalid string length"); it can still be caught.
- **JavaScript code steps: the time limit is strict.** A code step that hits its time limit fails with a time-out, also when its code caught the stop inside a promise and tried to return something afterwards.

### Fixed

- **Graphrt Studio: a Test run with a money limit on Graphrt Credit no longer stops with `price_missing`** before the model is called: a run asks the router for prices it does not have yet (#575).
- **Graphrt Studio: a Test run on the team's Graphrt Credit no longer stops at every model step with `actor_required`**: the member who pressed Test, Run now or answered an approval is named in the model requests the run makes in the background (#570).

## [0.4.12] - 2026-12-18

The app and Put it online run graphrt 1.1.0 (was 1.0.0).

### Changed

- **Put it online uses the graphrt CLI 1.1.0** (was 1.0.0), and the app runs agents with graphrt 1.1.0 (#563). These are the graphrt tools that list Telegram for AWS: "Answer on Telegram from AWS" on the Publish page of a chatbot (Graphrt Studio, added in 0.4.11) needs them, and with 1.0.0 the page said "needs newer graphrt tools" (graphrt#422).

## [0.4.11] - 2026-12-17

The app and Put it online run graphrt 1.0.0 (was 0.17.0).

### Added

- **Record a browser task** (New agent): once the Browser automation plugin is installed, a fourth card opens a small wizard. You confirm the page and the sites it may use, optionally log in first (the login is saved encrypted by the plugin), and do the task once in a browser window while the steps appear in the app. **Pause** leaves what you do out, **Mark as sensitive** drops a typed value, and **Finish recording** opens a check screen where you remove steps, choose "Ask every time" for a value, name the agent and save it. Saving can add the sites to the plugin's own list so the agent can run. The recording runs on a plugin process of its own, so the settings you stored are not changed. Passwords, codes and card numbers are never read by the plugin, and a login form is not recorded. It works in the desktop app only (the window opens on your screen). The recorder needs Browser automation 0.1.0-experimental.4 or newer.
- **Watch a test of a browser agent.** On the Test screen of an agent that opens a page with the Browser automation plugin, "Watch it in a browser window" (on by default) opens a real window and frames each click, typed value, key press and choice for a moment. Only that test is shown: the saved agent and its normal runs stay hidden. It needs the same plugin version and a screen; without one the test stops and says so.

- **A run that finished with items that failed says so.** A run in which some items of a loop failed and the rest went on (five pages that did not load, two products with no price) or in which a step that sends failed and the agent went on used to look like any finished run. The result screen now says "Finished in part: 2 of 5 items failed at Compare prices: missing output", Home (the card and the recent runs) and the Runs history show a yellow "Done in part" mark, and a scheduled run's notification says the same. The status of the run itself does not change. In the builder, a test run, the check against the request and the trial run of a draft no longer take such a run as a full success.

- **Answer on Telegram from AWS (Graphrt Studio).** On the Publish page of a chatbot, "Answer in chat apps" has a Telegram row: the owner types the bot token from @BotFather once (kept encrypted on the server, never shown again), ticks it and publishes. Telegram then posts each message to the published agent, so nothing has to keep running: the agent still costs nothing while idle. The app makes the webhook secret itself and keeps it for later versions, the deploy tells Telegram where the agent is, and Taking the agent offline removes that again. If Telegram could not be told (a wrong token), the done screen says so and why. It needs graphrt tools that list Telegram for AWS (graphrt 1.0); older ones say "needs newer graphrt tools" before anything is published. Fly.io and Google Cloud keep answering on Telegram by polling.

### Changed

- **Put it online uses the graphrt CLI 1.0.0** (was 0.17.0), and the app runs agents with graphrt 1.0.0, the first stable release of the runtime: from this version the agent file, the bundle and the plugin manifest formats change only in a backward compatible way. Agents made with earlier versions open and run as they are.
- **Pause in the recorder is the plugin's own** (`record_pause`, `record_resume`): nothing done while paused becomes a step, a warning or a value the plugin reads. The old "click away from a field first" note, and the app's own bookkeeping of paused steps ("Done while paused", steps that started out removed), are gone. A resume on another page adds an "open" step, and the review explains it.
- **The builder says less that is not so.** The trial of a new agent runs the steps it can run and says which ones it left out, and a build that does not run is marked not ready (#526, #531, #547). A reply or an approval that says the agent sends something is matched with the steps of the agent, channel by channel (#543, #546). A saved schedule is compared with the latest ask in the chat, days of the week included (#548).
- **Settings of an agent live in `config/settings.csv`** (#515): addresses and channels move there, an empty row that a required field reads marks the agent not ready before it is saved (#537), and a settings file asked as a run input with no example file is sent back to the builder (#547).
- **After a change in the chat, Best result only checks**: it tells you what is not right, item by item, and does not fix it by itself (#513).
- **Browser automation installs in one click** from the recorder wizard, with its Chromium (#534).

### Fixed

- A run cut off because the team's memory was full says so, with the limit, instead of "the app closed" (#541).
- The cost screen asks for the Graphrt sign in before it asks for prices, instead of showing a bare `invalid_token` error (#535).
- A model provider that is not set up says so for the team in Graphrt Studio, not "on this computer" (#517).
- The guards of personal data check the users' data, not the owner's own mailbox (#520, #529), and a file that a document step reads is kept in the saved agent (#530).

## [0.4.10] - 2026-12-12

The app and Put it online run graphrt 0.17.0 (was 0.15.0).

### Added

- **A plugin found to be harmful is turned off on your computer**: when the marketplace withdraws an installed version because it contains harmful software (a `security:malware:` reason; any other withdrawal still only warns), the app stops it, also while it runs, keeps it from loading and moves it aside. A catalog skill is turned off the same way. You are told in plain words on the Plugins page and in a notification; **Remove** deletes it, and it turns back on by itself if the marketplace takes the warning back. The app checks at start and every 6 hours while it is open (only when plugins or skills are installed; nothing about you is sent). The rule and the state are graphrt's own.
- **A warehouse query that only reads asks for no approval**: a `bigquery.query`, `snowflake.execute`, `postgres.query`, `mysql.query`, `sqlite.query` or `clickhouse.query` step whose SQL is written out in the step, is one `SELECT` and calls only built-in functions runs without an approval before it. Anything else still asks: SQL built from values, a second statement, comments, a change of data or of tables, and functions the app does not know.
- **Messages to your own team need no approval**: under Settings > Runner > Your team you list your email domain, addresses, chat channels or numbers. A message step whose every recipient is written in the step and listed runs without asking; anyone else still needs your approval, and a test run still sends nothing. The list is empty at first.
- **"Check the agent with sample data" is offline from the first run**: when the approved run was recorded and its files are copied whole, the model's answers of that run are written as cassettes in `tests/cassettes/`, so the first `graphrt eval` calls no model.

- **A new agent is checked against what you asked for**: after the draft is valid, a cheap model (Claude Haiku 5.5 of Graphrt Credit) makes a short checklist from your request, such as "every country in the data has its own paragraph" or "the Summary slide states this month's figures". With example files the agent then runs on them once. Its model steps use Gemini 3.5 Flash-Lite, or the agent's own model when Flash-Lite cannot answer, and a step that would send something only shows what it would send. The app checks what the agent made: each value named, the slides you named changed, no money amount of zero, no instruction words in the result, the file written. Claude Haiku 5.5 checks the rest from the agent's text results, with personal data masked. In the run itself the agent's model steps get the same data as in a normal run, so values from your example files can go to the model. What fails goes back to the builder as one change, at most twice. The chat lists each item with a mark. Only for builds on Graphrt Credit; the models, checks and words are in `brief_check.yaml`.
- **What a build costs is on the build screen**: one line shows the rupiah spent so far against the build's limit (Rp 75,000 with example files, Rp 25,000 without). Before the checks would take the build past Rp 50,000 you are asked, and a fix that would pass the limit is not started. The limits and prices are in `build_spend.yaml`.
- **The check of a new agent fixes step by step, and stops when it gets nowhere**: a fix after the check shows the builder what the agent made (personal data masked) and may send only the steps it changes instead of the whole document; the app puts them in by step id and checks the result like any draft. Chat changes and their repair rounds may do the same. The check stops when a fix leaves the same items failing, undoes a fix that makes it worse, stops when the builder asks you something, and whatever ends it keeps the best version it checked.
- **Choose how a new agent is built, Best result or Lower cost**: on New agent, "How to build it" shows both choices with what a build costs about (Rp 30,000 to 45,000 and Rp 7,000 to 26,000 with example files). Lower cost drafts with Gemini 3.8 Flash and repairs with Gemini 3.5 Flash-Lite. The choice is kept with the agent, so its later changes in the chat use the same models. It shows only when you build on Graphrt Credit and the router serves both models. The models and the estimates are in `build_modes.yaml`.
- **A change in the chat is checked against your request too**: when a change alters the steps of the agent, the check made after a build runs again for that change alone (its own cost limit, shown as "Cost of checking this change"). It does not send again what the build's check already sent, and a fix the app asks for never changes your schedule. A fix that leaves the trial failing is not saved.
- **Personal data you keep from the AI is guarded**: when your request says personal data must not go to the AI ("jangan dikirim ke AI", "must not go to the model"), the model steps are guarded as they are when a file has a personal column. A chatbot built in Lower cost answers on the economy model.
- **More kinds of background files**: `.json`, `.html`, `.yaml`, `.xml` and `.sql` files can be given to the builder as background, up to six files of 4,000 characters each.
- **Put it online uses the graphrt CLI 0.17.0** (was 0.15.0): `pii_guard` now also guards the agent, question and parameter steps, and a plugin changed after its install to ask for more permissions is not loaded until you approve it (graphrt 0.17.0).

### Changed

- **Repair rounds stop when the same problem keeps coming back**: after a problem returns once and the targeted round naming its steps does not fix it either, the build stops there instead of using every round left (round 30's p1 spent six rounds on one problem). A repair round that would pass the build's cost limit is not started either; a new agent then keeps its last draft and the chat says why.
- **The builder asks before it builds when the answer decides a plugin**: an agent that runs on a schedule and does not say where its data comes from, an email with no account to send it from (Gmail, Outlook or another provider over SMTP), and a message to people with no app named are now asked first. The agent waits in the chat with no steps and is built from your answer, instead of being built on a pasted input and asked afterwards. No model is used to ask.
- **The builder asks before it builds from a request that says too little**: "Buatkan saya chatbot" or "make me an agent" no longer becomes an agent built on a guess (a chatbot for a made-up shop). Any kind of agent is asked first, with no model call: a chatbot what the business is, what it answers, where its answers come from and where customers chat; other agents what they do, where their data comes from, what the result is and when they run. The chat opens with the questions and the answer builds the agent. A new chatbot's setup now opens on what it should do as the builder wrote it, and on its tone, instead of the words of the request.
- **A chatbot that waits for your answer opens its chat**: a chatbot the builder asked about before building it now opens the builder chat with the questions when it is opened from the sidebar, not an empty setup.
- **Plugins instead of steps written by hand**: a step that calls a web service by hand (for example a free exchange rate address) is sent back to the builder when a plugin the plugin search found for the job does it (for example Currency Rates), so the agent shows the plugin in its Needs.
- **Data checks with the steps the app has**: a job that asks for checks of its data (duplicates, empty values, totals that must match, QC) gets them counted with DuckDB and decided with a Rule check step, not by a model.
- **The builder's own faults are sent back before the agent exists**: a step no edge leads to (the run ended "succeeded" having made nothing), an email address written in a checked query, a code step that reads a column with a space in its name, and a recipient the job names that no step sends to. A step a change adds with no edge is connected after the step it reads last, and a schedule such as `7.30`, "every 15 minutes on weekdays" or "Monday to Saturday" is read as written.
- **Numbers the check could not place no longer reach an approval or a send**: a model step whose text can reach a step that sends outside the computer gets a rule that stops the run, with the numbers, before the approval card.

### Fixed

- **A chat change sends the steps it changes**: from its first request, a change of an agent is offered the patch format, and the builder is asked for only the steps it changes. Round 32's p2 wrote the whole document, about 18,800 tokens, on each of turns 2 to 5.
- **The check catches two more faults of a report**: the campaigns of another brand in a one-brand report (round 32's p2 showed Pinewood's and Tidewater's campaigns on Aurora Run's slides; which brand each campaign is of comes from the example transactions, read on this computer), and money written as stored ("IDR 720,695,525.3"). Both are app items in `brief_check.yaml`. The check's run also gives a one-value filter input one value: every brand joined matched no row.
- **A step the cheap model cannot answer is no longer a fix for the builder**: round 32's p2 narrative got no JSON from Haiku, and the check sent the builder into a costly rewrite. The check now tells a failure of the cheap model (`cheap_model_failures` in `brief_check.yaml`) apart from a failure of the workflow. It tries the run once with the agent's own model when the build can pay for it without asking, and otherwise checks the agent from its steps.
- **A patch the builder sends is read like a whole document**: round 32's patch held `fields: [items[*].status]`, which is not YAML as written. The app asked for the whole document, and the builder wrote 12,838 tokens and four repair rounds. Lists of selectors are now quoted in patches and documents alike, and a patch that still does not read is asked again as a patch.
- **The check of a new agent runs it the way the person's run does**: round 32 and a replay of the check on the agents of rounds 31 and 32 (real plugins on the example files, no model) found several false failures, now fixed:
  - A filter the person fills in (the DF values) takes the values of the example files, as the trial run of a draft does, instead of a made-up sample that matched no row. This includes an input that only names the column, such as "DF values to cover".
  - A model step moved to the cheap model no longer carries parameters it refuses (`temperature`, `run_model_drop_params` in `brief_check.yaml`).
  - A deck step's template map is written to the work folder before the run, as a real run does. Every deck agent failed there before ("No file at deck-maps/map.yaml"), and so did the Test card's run and the run of an example result.
  - The path of the file the agent saved is no longer taken for a leak. A path on a slide still is.
  - One paragraph on two slides of the same entry (a headline repeated in its box) is no longer taken for one paragraph on the slides of several entries.

  On the replay, the check now finds exactly what each round's real deck got wrong (last month's figures, one paragraph on five countries, raw JSON on the Summary slide, September's campaign slides) and nothing else.
- **The check of a new deck agent runs the agent, also before you install its plugins**: right after a build the deck's plugins (`pptx-template`, `text-compare`, `local-files`) are not installed yet, so the check could not run the agent and only read its steps (round 32's p1). The check now installs those the trial run of a draft may install (`installable_plugins` in `brief_check.yaml`), and shows the steps of any other missing plugin as what they would do, so the deck is still made and checked.
- **The check of a new agent reads what the deck really says**: it now adds its own items to every build from example files. The result must hold no raw data of a step and no file path (round 31's p2 showed a model's JSON on its Summary slide, p1 the template's path on its first slide). No slide with figures may still show the template's figures (p1's contribution and Summary slides, and the campaign slides of both, were last month's). No paragraph may be repeated on the slides of other entries (p1 had one country's paragraph on all five). A checklist item can also ask that the result names given words, such as the channels, outside leaked text. The checklist no longer adds a schedule or anything else the request does not name.
- **The check's trial run has the agent's rates**: the run on the example files had no `config/markets.csv`, so a report that converts money failed there when the person's run would not. The test runs now put the agent's rates in their work folder, as a real run does.
- **The check's fix reaches the builder**: its request went through the questions the app asks of a person's message, was answered "Where does the input data come from?" without a model, and the check stopped as if the builder had asked. A request of the app is now always a change for the builder.
- **The checklist of a long request is no longer lost**: the check against the request asked the cheap model for at most 1,500 tokens, and the ten items of a long Indonesian request did not fit, so the reply was cut and no item was kept (round 31's p1). The limit is now 4,000, items are asked to stay under 20 words, and a reply that is cut anyway keeps the items it wrote in full.
- **Taking an agent offline on AWS works again with the new tools**: graphrt 0.14.0 looked for the schedules of the agent in a group that is not its own and stopped. 0.15.0 fixes it (graphrt#355).

## [0.4.9] - 2026-12-10

Put it online runs graphrt 0.14.0. The app itself runs graphrt main after 0.14.0, for the Wait step (`delay`, graphrt#353).

### Added

- **A pause between two messages that you set**: an agent that sends to one person after another (the Maps to WhatsApp starter, or any loop that sends) now waits between two sends. The run form has two numbers, the shortest and the longest pause in seconds (5 and 15 unless you ask for others), and the agent picks a new wait between them each time, so messages do not go out at a fixed rhythm. It is a new step of its own, **Wait** (`delay`, graphrt#353), that you can also add in the Nodes view with a fixed number of seconds. A plugin's own limit between sends still applies on top (WhatsApp Web waits 30 seconds between two sends unless you change its setting).
- **Contacts messaged in an earlier run are left out**: the builder uses the **State Store** plugin (it keeps a small list on this computer, no network) to remember who was sent to. Before the loop the agent asks which numbers are new, and a number is remembered only after its message went out, so a skipped or failed one is offered again next run. The run report counts the ones left out. The starter asks for it; for another agent, say "skip the ones already messaged in earlier runs". The builder works the same way for any list that must not be handled twice (orders, comments, leads).
- **Several access keys for an agent online on AWS**: under Connection details, **Access keys** lists the keys of the agent by name. **Add a key** makes one for a person or an app (shown once, kept encrypted in Graphrt Studio or on this computer), and **Turn off** stops one key without touching the others. The last key cannot be turned off. Needs graphrt 0.14.0 (graphrt#338). **Make a new key** still replaces the key called default.
- **Secrets of an agent on AWS are kept in AWS Secrets Manager**: when the agent goes online on AWS Lambda, each key it needs (model keys, channel tokens) is saved as a secret of your AWS account named graphrt/<agent>/<NAME> and the online copy reads it when it starts. The value is not stored in the function and never passes your browser. A secret costs about US$0.40 a month and is deleted when the agent goes offline. Where the AWS user may not use Secrets Manager yet, the key goes the old way. Needs graphrt 0.14.0.

### Changed

- **One question per business, also with a file and a picture**: asked to send a file and a picture with each message, the builder (seen with gpt-5.4-mini) put a second and a third approval before each attachment, three questions per business. One approval now covers a message and what goes with it: the builder is told so, and a draft that asks again about something already approved, with nothing new written in between, goes back once. A second question stays when you ask for one.
- **A change is never answered with an empty reply**: when the model changed the agent and wrote no word about it (seen with gpt-5.4-mini next to a correct summary line), the app asks it once more for the sentences alone, and says what changed itself when that comes back empty too. The same for a new agent.
- **A plugin you name in full is always offered to the builder**: the plugin search reads the first 300 characters of a request and ranks by meaning, so a plugin named at the end of a long request for a small part of the job (`state-store` in the starter) was never listed and no draft used it. A catalog plugin whose full name of two words or more is in your message (`state-store`, `whatsapp-web`) is now listed first. The name is matched on this computer; nothing more is sent.
- **A link or an email address you gave stays through later changes**: a change that split the writing step in two (analyse the business, then write) lost the link and the address asked for two messages earlier. A link or address the writing steps held before a change and that is nowhere after it is asked for once more, and said plainly when it is still missing. Asking to remove it still removes it.
- **What an agent remembers between runs is written as well as read**: a draft that asks the State Store which ids are new and never marks one, or reads the ids from a place that is empty (a field of a list), goes back with what to write.
- **The Maps to WhatsApp starter** asks for the pause and for leaving out the numbers already messaged, and its run report counts them.
- **Put it online uses the graphrt CLI 0.14.0** (was 0.12.1): the command line tool the app downloads for a deploy is the 0.14.0 release, which can run an AWS Lambda agent on a schedule (`--schedule`, graphrt#337) and prints the new key of `add-api-key` (graphrt#343). The runtime inside the app is unchanged.
- **New agent says what each kind of agent is, and uses the full width of the page**: under Advanced options, every choice of "Kind of agent" (Let Graphrt decide, Do a task, Answer customers, Chain agents, Agent team) shows a short hint with an example when you point at it, reach it with the keyboard or tap it. The description box, Advanced options and the templates are now as wide as Home and Runs, not a narrow column in the middle.
- **The hint of a kind of agent looks like the other popups**: in the dark theme the hint under "Kind of agent" on New agent was a white box. It now has the colour of the page with a thin border and a soft shadow, like the list of a dropdown, in the light and the dark theme.

## [0.4.8] - 2026-12-09

The app and Put it online run graphrt 0.12.1 (unchanged).

### Changed

- **The builder asks its model to reason less before a draft or a repair**: every call of the builder now asks for a reasoning effort (`low` unless changed), in the words of whichever provider is used: Graphrt Credit, OpenAI and Azure OpenAI reasoning models, Claude, Gemini 3. A provider or model without such a setting is sent nothing. At the models' own defaults the reasoning took up to two minutes before the first word and used up the whole reply limit. Change it with `reasoning_effort` in `src-tauri/src/agent_builder/reply_limits.yaml` (`low`, `medium`, `high`, or empty for the model's default), or without a rebuild with the environment variable `GRAPHRT_BUILDER_REASONING_EFFORT`.

### Fixed

- **A file or picture you pick for a run can be sent on WhatsApp Web**: a file picked on the run form only reached the file tools and the data plugins, so an outreach agent could show a promo file in its question and never send it. A plugin that reads files only from folders its own setting lists (WhatsApp Web's `send_file` and `WHATSAPP_WEB_ALLOWED_FILE_DIRS`) now gets the agent's own folder as that setting for the run, unless you set it yourself, the picked file is copied there, and the builder gives the step the path of that copy (`{{#sys.run_dir#}}/uploads/...`), behind a branch when the file is optional. Pictures, PDFs and office documents; no video yet. Not tried against a real WhatsApp account.
- **The builder makes the change you ask for instead of offering to**: a message that says how something must be ("pesannya harus warm", "saya mau kirim file juga") was answered with "if you want, I can change it" by a small model. It is asked once more to make the change. When it is asked for something the document still lacks and answers without a document, the change it had already made is kept. A step added inside a loop without saying so is put into the loop (the "edge crosses scopes" error that ended three repair rounds), and a `Brief` written inside the document is taken out of it.
- **The reply is in the language you wrote the message in**: an agent started from an English starter was answered in English whatever you wrote, and its texts were translated on the side. The reply follows your message; the agent keeps its language until you ask to change it.
- **A change sees every step of the plugins the agent already uses**: when those plugins were not installed yet, a change such as "also send the file" was not shown the plugin's other steps, and the builder answered that no step could send a file.
- **The builder computes what must be exact, and uses what it asks for**: an outreach agent it made bounded "at most 20" with a branch, a fixed text and a model step that "rounds the number" (the search then failed on a number given as text), counted its run report with a model, asked at every run for a file, a picture and a channel that no step used, gave the writing step only the name of each business, and answered "I split it into two inputs" over a document that had not changed. The builder now knows the `code` step and is told that bounding, counting, filtering and cleaning a phone number are computed, never a model's work; its worked example bounds the number, filters the list, lets you change the message in the approval, gives every item a status and counts the report. Each plugin step's line says what its outputs hold and, for the steps your words ask for, what each field wants. A draft goes back to the model when a number field reads a model's text, a step reads an output the plugin step does not have, a choice, switch or file the run asks for is used by no step, or a picked file is handed to a plugin that cannot open it (WhatsApp Web cannot send a picked file yet: it takes a link). A name, link or email address you give, and an input you ask for, are asked for once more when the changed document does not hold them, and the reply says plainly what is still missing.

## [0.4.7] - 2026-12-09

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **A published agent can run by itself, and a chatbot can answer in WhatsApp, Slack and Teams, from Graphrt Studio**: on the Publish page, **Runs by itself** adds the times the agent runs with no one clicking (every day, weekdays or chosen days, a time, a time zone, and the agent's inputs for every run). They run in prod (dev never runs by itself) and start when you promote to prod, as Amazon EventBridge Scheduler schedules that call the Lambda function, so nothing runs in between and a missed fire is never repeated. **Answer in chat apps** turns on WhatsApp Business, Slack and Teams for a chatbot once its values are saved in the chatbot's Connect step (only the owner saves them). Slack in Studio uses the Events API: a bot token and a signing secret, checked with Slack, and a Request URL to paste into the Slack app. Telegram and a personal WhatsApp stay on the computer. It needs graphrt with `--schedule` (graphrt#337) and a Studio that has a role for schedules (`schedulesAvailable` in `studio_publish_info`).
- **Always on in Graphrt Studio runs where your team wants**: under *Always on* the owner picks Fly.io, Google Cloud (Cloud Run) or a computer or server of the team's own. Google Cloud connects with the JSON key of a service account (checked with Google, kept sealed on the server, never shown again) and uses the same project and region picker as the app. *A computer or server of our own* opens My own server: the agent file saves from the browser, the Docker command is shown, and a running server can be connected to see its runs in Runs. Azure and Kubernetes are not offered: the graphrt tools cannot put agents there yet.
- **Dev and prod for an agent published from Studio**: a publish goes to **dev** first, a separate copy of the API (its function is named `<name>-dev`, with its own address, versions and access key). When it works, **Promote to prod** puts the very agent file that was tried in dev into **prod**, as the next version of prod, after one more question. Prod keeps the **Versions** card with **Restore** to go back, pause and take offline, and dev has its own. A dev copy never answers customers on WhatsApp or Teams. **Keys for dev and prod** shows each key the agent needs: both use the key your team saved, and either can be given a key of its own (kept in the credential store, never shown again). What was published before is prod; its names, address and key do not change. The desktop app is unchanged: it has prod only.
- **Knowledge bases in Graphrt Studio**: the Knowledge pages work in Studio too (#412).
- **The publish card shows the tidy API address**: an agent published from Studio shows `<team>.studio.graphrt.com/api/<name>`, the address the server names (#410, #424).
- **Graphrt Studio marks and skips plugins that only run on Desktop**: a plugin the catalog marks as desktop only (it needs your own computer) is shown with the reason and no install in Studio, and the builder there does not choose it (#413).
- Graphrt Studio without the internet (self-host, air-gapped): the page hides what needs it (Put it online, sources that sign in to Google, Notion or SharePoint) and says why in one line, and plugins and the plugin runtime can be read from an offline folder instead of GitHub and nodejs.org.

### Fixed

- **Experimental plugins exist for the builder again, with their warning**: a plugin that is only published as a pre-release (the experimental ones, such as Google Maps Scraper and WhatsApp Web, whose stable versions were withdrawn, and plugins not yet released as stable) was in no catalog the app read, so the builder answered that it "is not in the list of plugins I can use" and quietly built with another plugin (a WhatsApp Business number instead of your own WhatsApp). Such a plugin is now offered at its pre-release: it is on the Plugins page, the builder finds it through the marketplace search, and it installs from the "needs plugins" card after your approval, as before. The builder is told that an experimental plugin is your choice: it uses the one you name, says in its reply that it is experimental and what the risk is, and offers the official plugin as a choice, never as a silent replacement. When its reply leaves that out, the app adds the sentence itself. The card shows **Experimental** and **Desktop only** badges with the terms-of-service risk before the install button.
- **A job that names one plugin in full has chosen its channel**: "send with the whatsapp-web plugin" was still treated as "WhatsApp, which could be two plugins", so the builder was told not to pick and built no sending step. This is what the **Find businesses on Maps and message them on WhatsApp** starter ran into.
- **The install card no longer lists plain settings as secrets**: limits, versions and switches (`GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS`, `WHATSAPP_GRAPH_VERSION`, `WHATSAPP_TOOL_ALLOW_SEND`) were listed under "Asks for secrets or tokens". Only keys, tokens and passwords are listed there now; the rest is under **Settings**.
- **The builder's summary shows once while it builds**: when a repair round wrote the same summary again, the build screen showed the paragraph twice.
- **The builder answers in the language you wrote in with Claude Code**: a Claude Code set to always answer in one language (`"language"` in its settings) answered an English request in that language, whatever the builder asked for. The app now clears that one setting for its own calls.
- **Agents built for a plugin event use the event's field names**: the builder was never told what an event carries, so for "when a new release is published" it invented inputs (`git_repo`, `release_tag`) and every run the GitHub trigger started stopped with `input git_repo is required`. The builder's plugin list now names each installed trigger and the exact names of its event fields (`repo`, `tag`, `name`, `notes` for GitHub releases) and is told to use them and not to poll the service itself. The schedule dialog lists what the chosen event fills in and warns about required inputs it does not fill, and hides the per-run inputs while the agent runs by hand.
- **Builder, rounds 19 and 20**: empty facts, a filter question asked when nothing filters, claims in the reply the document did not hold, the language of a change, the template map of a deck, and the session and tier of a change (#417); a run goes on to the deck, text template maps, a system prompt that stays the same across turns so the provider's cache holds, and one question per subject (#422).
- **Graphrt Credit**: a provider behind Graphrt Credit that refuses a call is reported as a trouble of the service, not as your balance (#425).
- **Push to GitHub from Studio**: an installation token whose repository permissions are all false no longer counts as read-only, so a push to a new repository works (#423).
- **Drafts in an approval step can be edited, and the edit is what goes on**: when the builder made an agent that shows drafts and asks you to edit or approve, the drafts were only text in the question, the form held a note field, and the steps after it (and the run's results) still used the model's original text, so nothing you wrote reached the result. A draft shown in a question is now an editable box filled with the model's text, and everything after the question reads what you left in the box. The example agents the builder learns from use the same shape, so a message you changed is the message that is sent.

## [0.4.6] - 2026-12-09

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **A second place to publish in Graphrt Studio: Always on**: Publish as API has a new card, Where. *Answers when called* is AWS Lambda as before (one call at most 15 minutes). *Always on* keeps a copy running in the team's own Fly.io account, for answering on Telegram or Slack and for jobs that take longer than 15 minutes. The owner of the team pastes a Fly.io access key once (it is checked, kept sealed on the server and never shown again) and picks the Fly.io organization; a chatbot can be given its Telegram bot token and its Slack bot and app tokens, which go to the copy as secrets, and with a chat app on the copy never sleeps. Without one, **Sleep when nobody uses it** costs less. AWS Lambda refuses a Telegram or Slack chat in plain words. Telegram and Slack are `--channel telegram` and `--channel slack` of graphrt.
- **Keep a run, play it again for free, compare two runs**: on a finished run in Runs (and on the test result) a card shows whether the run was recorded: what it asked the AI model and the tools, and what came back. **Play it again, free** starts a new run served from the recording, with no AI model call and no cost. **Compare with another run** lists the steps that did the same and the steps that differ, with what was sent differently and what came back. A run that was not recorded offers **Run again and keep a recording**. Settings > Privacy and data has **Keep a recording of every run** (off by default: a recording holds the prompts and answers, and stays on this computer). It is graphrt's `--record`, `--replay` and `recording diff`.
- **What a run costs, and a cheaper model for the same job**: before a test, **Estimate the cost** shows what one run is expected to cost in rupiah (from the tokens of a recorded run when there is one, else a rougher guess from the agent's instructions), with the price list of the Graphrt router. On a recorded run that worked, **See which cheaper models to try** shows the models worth trying and what the test costs before anything is spent; after you confirm, the recorded run is played on them and each step is marked move or keep. **Use this model** changes the agent after one more question, as a new version (the old one stays in its history). It is graphrt's `estimate` and `savings`; the advice is about the recorded run and says so.
- **A failed run can be mended, with your approval**: on a run that failed and was recorded, **Look for a fix** asks your AI model for the smallest change to the agent (one to three requests), proves it against the failed run and earlier good runs with their recordings (no AI call), and shows the change as a diff. **Approve the fix** saves it as a new version; **No thanks** changes nothing. A failure no edit can fix (a refused key, a quota, no network) says so and proposes nothing, and secrets, permissions, plugins, tools, models and the structure of the agent are never edited. It is graphrt's `heal`.
- **Studio admin lists what was changed**: under the activity log, the Admin page of Graphrt Studio has a new card with the keys, secrets and publishing settings changed in Studio itself: when, who, what, which name and the result (done, denied or failed). Only names are kept, never a key or a secret value. (#411)
- **A simpler New agent page, and a file dropped anywhere is attached**: the page is now one big box ("What should your agent do?"), **Attach files** and a clear teal **Build agent**; Graphrt decides the kind of agent from what you write. The four kind pills, where the agent runs and the model moved into a closed **Advanced options** (the kind starts at "Let Graphrt decide"). A file dropped anywhere on the page (the sidebar and the margins included, in the browser, Studio and the desktop app) is attached like with **Attach files**, and a browser no longer opens a file dropped beside the form. A file that cannot be attached (a picture, an unknown type) now says so in a notice that stays until you close it; before, the reason showed only while dragging. The Graphrt Credit model (`graphrt-auto`) reads **Graphrt Router Model** in every picker; its id is unchanged, so routing and billing are not affected. (#398)
- **Sign out** in the sidebar of Graphrt Studio ends the session at the server and goes to the sign-in page (#397).
- **A Plugins page that is easier to filter**: the search is now wide, above the filters, because with a long catalog it is the main tool. The status (All, Installed, Updates, Needs attention) is a segmented control, apart from the category chips, which are lighter outline chips under a "Category" label on one row that scrolls sideways on a phone. Updates and Needs attention show only while they have something to show. "Update automatically" is a setting, not a filter, so it moved next to "Check for updates" as a switch.
- **A plugin update that asks for more is shown to you first**: when a newer version of a plugin asks for more than the one you have (a new web site it connects to, a folder it reads or changes, a program it starts, a secret, a setting), **Update** opens a question that lists what is new and what is dropped, and the update is installed only when you approve it. It is the same as `--approve-permissions` of the graphrt command line. An update that asks for more is refused if it comes without that approval, and if it asks for more than what you approved. The plugin page now lists the web sites, folders and programs a plugin says it needs, with a note that these are the plugin's own words: graphrt shows them and asks before they grow, it does not confine the plugin to them yet.
- **The builder keeps personal data away from the model**: when an example file you attach holds personal data (a column of emails or phone numbers, or one named like it), every `llm` step of the agent it builds gets graphrt's `pii_guard: block`, so a step that is about to send personal data stops with a plain message that names the type and place but never the value. When the `pii-mask` plugin is in the catalog, an `llm` step that reads text a person types is wrapped with it: the personal data is replaced by tokens such as `[EMAIL_1]` before the model and put back in the answer. A step that sets its own `pii_guard` keeps it. The guard covers the `llm` step; the `agent`, `question-classifier` and `parameter-extractor` steps are not checked by graphrt yet.

### Fixed

- **Graphrt Credit and the builder**: a build starts at 16000 output tokens and goes to 32000 only after a cut reply (#399); repairs pin the standard tier and fit the output to the balance, and a repair cut short by the balance is refused, not saved (#404). The usage chunk of the router now counts cache reads and writes (graphrt pin, #402).
- **Releases**: the macOS job has 150 minutes instead of 90, because the 0.4.5 build went past 90 (#403).

## [0.4.5] - 2026-12-09

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **Graphrt Credit follows the router's contract more closely**: a very expensive step asks for a confirmation that is remembered per member (not once for the whole team), and the app follows the router's tool calls, wallet call and code words (#354). Each build is one router conversation (`x-graphrt-session`, no tier pin) and the log says who served each call (#391); the build id is also sent as `x-graphrt-run-id`, so the router asks you to confirm an expensive step once per build instead of at every call (#394). A build waits for a Graphrt Credit confirmation and then goes on (#390).
- **The builder writes who said yes or no**: when the builder makes an approval question, the buttons that mean yes or no (Send, Approve, Go / Skip, Cancel, Reject) carry `outcome: approve` or `outcome: reject`, and a button that is only a choice carries none. The ready-made and sample agents with an approval do the same. A workflow that writes any other word is refused with a plain message (the builder repairs it by itself; in the editor it shows as a problem on the step). See `docs/business-view.md`.
- **Figures with sources, from the builder to the canvas and the review**: when a job states figures (a summary, a recap, a report of deals or sales), the builder now adds a `fact-set` step after the step that computes them and makes the model step cite each figure, so the agent it builds shows where its figures come from (it does this for a text; a deck filled from a model's fields is not covered yet). The source card of a figure has **Open the step on the canvas**, which opens the Nodes tab with that step selected. The review of a run waiting for an answer underlines the figures of each question the same way.
- **Capabilities tabs you can see**: Plugins, Skills, Knowledge and Connections are now a row of tabs with an underline (teal for the open one) under the area title "Capabilities" ("Kemampuan"), no longer small pills that looked like the filter chips below. Studio still has no Knowledge tab, because Studio has no knowledge bases yet.
- **Approve or reject, for the team's activity**: a button of an approval step can say what it means with `outcome: approve` or `outcome: reject` on the action in the workflow. When someone presses it, the answer sent to the run carries that meaning, so a Studio server can write "approved" or "declined" instead of only "answered". Only what the workflow says counts: a button is never taken for a yes or a no from its name or text, and a step with a free choice or a form is left as it is. graphrt ignores the key. Shape in `docs/business-view.md`.
- **Clearer run errors**: a run that stops because the AI account is out of credit (`model_quota`) or a linked account was signed out (`session_logged_out`) now gets its own plain explanation in English and Indonesian; the guessed `insufficient_quota` and `quota_exceeded` are gone.
- **Where a figure comes from**: when a run's answer holds figures that a workflow sourced (the `fact-set` node and `grounding.cite` of the `llm` node, graphrt#313), the answer on the run result shows them underlined. Point at one, or click it, to read in plain words which data it comes from, the column and row, when it was taken and, under "Show the query", the query. A figure the workflow could not source is marked with a dotted amber line and says so, so it is checked before it is used. Nothing changes for a run without sources, and nothing new is stored: the sources are read from the run's own log. See graphrt `docs/provenance.md`.
- **Build from an example of the result**: on New agent, attach the input you have (a CSV, an Excel file) and a file you mark **The result I want** (last month's report as a table, a document or JSON). After the builder makes the agent it runs it on your example input, compares what it made with your result and, while it does not match, asks the builder to close the gaps (at most 3 fixes and 60 model calls, then it stops and says what is left). The comparison uses no model: every figure of your result must appear in what the agent made (`1.2 million` counts for `1,234,567`) and its columns, sections or JSON fields must exist; wording, order of rows and style are not checked. The chat says in plain words what did not match, and an agent that writes your figures into its own steps instead of working them out is told to calculate them. The builder only reads the structure of your result when it drafts, never its values, and still asks where the real data comes from. The example, a copy of the workflow and a `graphrt eval` test are kept in `<app data>/example-cases/<agent id>/example-1/`, so `graphrt eval example.eval.yaml` runs it again. See `docs/build-from-examples.md`.
- **The chat next to the agent can be resized and hidden**: drag the thin edge between the chat and the agent to make the chat wider or narrower (320 px up to 60% of the window; the left and right arrow keys do the same when the edge is focused, double-click puts it back to the default width). The arrow button in the chat header hides the chat in every tab (Steps, Nodes, Runs, Source), not only in Nodes, and the small strip it leaves opens it again. ⌘\ (macOS) or Ctrl+\ also hides and shows it. The width and the hidden/shown choice are remembered on this computer.
- **Sign in to Graphrt Credit from its card**: Connections > AI models has **Sign in with Graphrt** instead of pasting a token. It opens the browser (the same account sign in as Settings > Team server), keeps you signed in on its own and has **Sign out**. When the sign in ends the card says so and offers **Sign in again**. Pasting a token stays under "Advanced". See `docs/graphrt-credit.md`.
- **Top up asks Graphrt for the payment page**: **Top up** (card, low-credit banner and the "not enough credit" window) takes an amount (at least Rp 50.000), opens the payment page Graphrt creates for it in your browser and updates the balance when the payment arrives. Only a team owner can top up the team credit. You pick how to pay on that page. When Graphrt cannot take the top up now (not online yet, busy, too many tries) the dialog says so in plain words, with when you can try again, and nothing is charged. The `GRAPHRT_TOP_UP_URL` setting is gone.
- **Files and pictures in the chat with the builder**: next to Send there is now a paperclip, you can drop files anywhere on the chat (a dashed area shows while you drag), and paste a screenshot from the clipboard. Each file shows as a chip (a small thumbnail for a picture) that you can remove before sending, and stays under your message afterwards, also when you open the agent again. A picture goes to the builder's model as an image; if that model cannot look at pictures (an older or local one) the app says so and names the model instead of dropping the picture. A document (PDF, Word, Excel, CSV, PowerPoint, text, Markdown) is read by the builder, and the builder decides what it is for, without asking you: when your request or the file's name says the agent should look things up in it (a price list, an FAQ) it goes into the agent's knowledge, otherwise it is background for that conversation only, as a short text with emails, phone numbers and ID numbers hidden. The builder's reply says which. One message takes up to 8 files (4 pictures), 25 MB each; a file that is too large, of a type that is not taken or without readable text is refused with the reason. See `docs/builder-chat-files.md`.
- **One notification center, the bell**: a bell next to the logo in the sidebar shows how many notifications you have not read. Click it for the list (newest first), click a row to open what it is about (the run, the agent, Put it online, Connections...), "Mark all as read" and "Clear read" tidy it. It collects what used to be spread over toasts, system notifications and logs: a run finished, failed or waits for your approval, a chatbot hands a customer chat over, a teammate changed an agent you share, a knowledge base is ready or could not be read, Graphrt credit is low or used up (told once per episode, also while no screen shows the balance), an agent went online or could not, a plugin was installed or broke, a new graphrt version, and the daily summary. Settings > Notifications has one row per kind with two switches: "In graphrt" (the bell) and "System notification" (the operating system's), plus "Send a test notification". Defaults: everything is in the bell; approvals, failures, credit, updates, deploys and problems also reach you outside the app. The older switches (approval, failure, chat, daily summary, update) keep what you chose until you change a row. In Graphrt Studio the same bell and settings work in the browser, with "Notifications on this browser" for push (needs the server to have a push key).
- **One queue in Inbox**: runs waiting for your approval now show at the top of Inbox, above the chats, and the Inbox count in the sidebar adds them to the waiting chats. The Review screen belongs to Inbox in the sidebar.
- **Studio: team activity and comments**: Home shows what your team did (who ran, approved or changed which agent) and the run review has team comments. Viewers can read, operators and owners can write. Nothing shows in the desktop app, and nothing while the Studio server does not support it yet.
- **Failed runs in your language**: when graphrt gives an error the app does not know, the headline in Indonesian is now a plain sentence instead of the English message; the original message stays in the details of the run.
- **Out of credit and logged out errors** are explained in plain words when graphrt reports them.
- **"Last 7 days" on Home**: four tiles at the top of Home with the runs done, how often they worked, an estimate of the time saved and the main result. The time saved is runs that worked times the minutes one run replaces (5 to 60, you choose, default 10) and is labelled as an estimate. Nothing shows until a run has finished that week. Common result names (messages sent, emails summarized...) are translated, and "This month" shows the AI cost when runs report one instead of AI tokens. See docs/business-view.md.
- **Push to GitHub**: next to *Export project (zip)* on the Source tab, a short wizard puts the same project (workflow, SQL and instruction files, `graphrt.yaml`, README, no example data) in a GitHub repository: a new one (private by default) or one that exists. A repository with content gets a new branch and a pull request; pushing straight to the default branch shows what changes and needs your confirmation. The next push goes to the same place in one click, and Import (*From GitHub*) reads the repository back. No password or token is typed: the desktop app uses the GitHub sign-in the computer already has, Graphrt Studio the team's GitHub App (owners and operators only). See `docs/push-to-github.md`.

### Fixed

- **A builder reply cut at the output limit is continued** instead of being lost (#390). A build you did not confirm keeps its last draft, and the measuring harness sends one session per build (#392).
- **More builder checks** from the retests of rounds 14 to 16 (#355, #370, #371, #372, #378, #379, #380), and a 402 from the router is read as a credit refusal (#386, #384, #350).

## [0.4.4] - 2026-12-07

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **One Capabilities area**: Connections, Plugins, Skills and Knowledge are now the tabs of one sidebar item, "Capabilities" ("Kemampuan"), which opens the tab you used last. Each page keeps its own address, so every link and bookmark still works. The plugin update count moved onto the new item. Studio has no Knowledge tab yet.
- **Graphrt Credit, next to your own AI keys**: Connections > AI models has a new first card, "Graphrt Credit". Paste your Graphrt token and your agents and the builder pay with Graphrt credit instead of a key of your own. The card shows your balance and a Top up button, and a banner warns you on Connections and on the New agent screen when the credit runs low. With credit connected and no default chosen, new agents use it; a key you chose as the default always wins, and the app never switches between credit and your keys by itself. When a step is refused because the credit is not enough, a dialog explains it in plain words and offers Top up or "Use my own AI key"; for a very expensive step it asks you to confirm first. Nothing is active without a token, Amazon Bedrock and every other key work as before, and an agent that uses credit cannot be put online yet. See `docs/graphrt-credit.md` for what the router is expected to answer.
- **Drop files anywhere on the New agent page, and the builder decides what each file is for**: you can drop files on the whole page, not only on the prompt box. For each file the builder picks a role: an example of the input or the output, background to read before it builds, or knowledge the agent searches when it runs. The role is shown next to the file. (#339, #342)
- **The builder asks which account to read from** when several plugins fit a job that reads email or a calendar (Gmail, Microsoft 365, IMAP), and keeps your answer in the brief. A named provider or a single fitting plugin asks nothing. (#332)
- **The narrative part of a deck's template map is written from the deck's own structure**: for a deck with no marks whose slides repeat per country, the text of each narrative entry goes under the overall paragraph of its country's slide. The tables of such a deck are filled from the blocks of the template workbook. (#331, #340)
- **A second offline backup catalog key is trusted** for plugin catalogs (A36570A49E8797F7). (#337)
- **A "Test run" before you try your own agent**: when a new agent is built, the builder runs it once on example input and shows a card in the chat with what it made, the steps it ran and any error. By default it uses sample data (shaped like the source you named: an API, WhatsApp, email, a file) and a fixture model, so no model is called and it costs nothing. "Run with real data" uses the agent's real model and the reads you trust. Anything that would send (an email, a WhatsApp message, a write to an API) is only previewed, in both modes. The card has "Continue to try it" and "Fix it in chat". When a step fails, the builder fixes it and tests again, at most twice, then shows the result as it is. The card also says how many model calls the test made. (#334)

### Fixed

- **A file dropped on the template cards or the margins of New agent now works**: the drop area used to be only the prompt form. (#342)
- **More checks of a draft before the first run**, from the builder retests: a result named like a column no table has, and two result sets of many rows crossed, are sent back (#333); a table named like a result column is no false alarm, and a check the model keeps failing is given up and said to you (#336); a rule that compares a table with itself is left out and said, a deck's values point at the narrative, and a failure never asks for a file that is already attached (#335); two inputs of one workbook become one, and "no semicolons" style bans become checks (#330); rule values are checked against the data, a per-country fact needs the country key, and a deck input is kept when a template tab is read through it (#338); the language you ask for is kept in prompts, an email next to data is no mailbox, a filter that differs only in case goes back to the model, and a month cast to a date is mended (#340); a warning when a source does not match, and repair replies carry the document (#341).
- **Security audit**: `serde_json` 1.0.157 for RUSTSEC-2026-0649. (#343)

## [0.4.3] - 2026-12-06

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **The builder writes the template map of a deck that has no marks**: when your example deck has no `{{...}}` marks, the builder now reads the deck's own labels (the header and row names of each table, and paragraphs that start with a label such as `Overall performance:`) and the model writes a map that says which number goes in which cell. A layout the deck repeats for each country is written once. The map is checked against the deck before it is kept: every slide title, table, row, box and paragraph it names must exist in the deck, every `{{value}}` must be a name from `values` or a field of the rows it goes through, and the map must reach at least one cell, box or paragraph. If the check fails, the draft goes back to the model with what the deck really has. When you run the agent, the map is saved as `deck-maps/<step>.yaml` in the agent's folder, because the plugin reads the map from a file. Emails and phone-like texts in the deck are never quoted to the model. (#328)
- **A better question when there is still no map**: the question now lists the places found in the deck and the numbers the query gives (for example `countries (code, crm)`), and asks which goes where. Nothing is guessed. (#328)

### Fixed

These come from a comparison run where Claude Sonnet 4.6 built an agent (the sixth retest of the builder). The checks catch the cases we found. They do not promise that every draft is right, and a small model can still vary from run to run, so test an agent before you rely on it.

- **A step the engine refuses is caught before the run**: before a plugin step runs, the engine adds a `_raw` copy next to every text that holds a variable, also inside nested objects, and `ui-render` refuses that unknown field. A variable inside a tile, a card element or a series failed at the first run. The builder now sends such a step back with the cure (use one variable for the whole field from a query, and keep a tile `value` to a number or a text of at most 60 characters). The `ui-render` steps are also part of the trial run that uses no model, so the real plugin checks them on your example files, including steps added by a revision. (#327)
- **A deck that stays empty now stops the run**: the guard for a deck with no marks and no template map used to end the run as succeeded with a flag. It now stops the run with an error. (#327)
- **The whole sheet no longer reaches the prompt twice**: when a step read `{{#blocks.data.digest#}}` or `.names`, the app changed it to the whole data, so the sheet came in twice (about 57,000 tokens in the case we saw). These paths are now kept for `excel-csv.extract_blocks`, and old drafts that read the whole data are changed to read names and digest. (#327)
- **Claims about data in a reply are checked**: when a reply says a prompt reads a data reference written in backticks, the builder checks it against the document and says what is so. (#327)
- **Segment numbers under the wrong country**: a new check looks at a fact that has no key for the entity (for example the country) when the prompt asks for one entry per country. The draft goes back: split the fact by country, or say it is for the overall summary. (#327)
- **Customers are not orders**: a new check catches `count(DISTINCT <order number>)` named as customers. The draft goes back with the identity column of your example files (hashed in `hash_columns`, never dropped), or it must call the number "orders" and say so when your files have no such column. (#327)
- **No internal label in replies**: the label `other = ...` is no longer shown as a field name in a reply. (#327)

### Not done yet

- The deck map shows inline in the agent. It is not split into a separate file in the project folder, because a run reads the stored document and the project folder is only a copy made from it. A map file there would not reach a run.
- The dry check of the map uses the facts we read from the deck. It does not run the plugin. A check outside the test suite with the real `pptx-template` plugin on a sample deck changed 22 table cells, but that was one deck and a map made by hand in the builder's shape.
- We did not measure on a real model whether a deck is filled from start to end after these changes, and no model was called for them. How much they change what a real model writes is not known yet.
- The map only matches the paragraphs of the deck's boxes. Whole-box text, pictures and positions are left to the plugin.
- A request such as "show me which checks you do" is still not handled.
- A small model can still vary from run to run, so a draft can differ between two tries.
- The Sonnet comparison shows that most of what is still wrong sits in the builder, not in the model.

## [0.4.2] - 2026-12-05

The app and Put it online run graphrt 0.12.1 (unchanged).

### Fixed

These come from the fifth retest of the builder. The checks catch the cases we found. They do not promise that every draft is right, and a small model can still vary from run to run, so test an agent before you rely on it. We did not call a model for these changes, so we have not measured how much they change what a real model writes.

- **A deck with no place to fill**: when the plugin that fills a deck says `replaced`, it only means that a deck with that name was already there and was overwritten. It does not mean the deck was filled. The builder now reads the `{{...}}` marks of your example deck. A deck with no marks and no `map` becomes a question to you (give a template map, or add marks to the deck). A deck whose marks match none of the names in `values` goes back to the model, and becomes a question if it still does not match. When the run is made, a deck we know has no marks also gets a warning check that flags a run where the table cells came out the same as in the template, and the flag shows in the result. This check is only added for a deck we know has no marks. A deck that is not attached, or that has marks, is not covered, because there the plugin itself reports values that have no place. (#324)
- **Example numbers in a report**: the guide for run results used `messages_sent` and `places_found` as examples, and drafts copied them into reports that sent nothing and looked up nothing. The guide now says to count only what the job really counted, and a report summary should start with what was found, not with a line such as "Template blocks found: 7". A local draft that still carries those two example names has them removed. (#324)
- **One entry per segment, with a spelled-out title**: when you ask for text "per country" and "per segment", the builder adds one sentence to the request to the model that asks for one entry for each kind you named and that the instructions do not already name, with a title written as a name and not as a code or sheet label. (#324)
- **No extra helper sentence when the instructions already say it**: the sentence about the blocks is no longer added when the model's instruction already says what it covers in its own words ("one section per country and one section per segment"). A step keeps one such paragraph, and it does not pile up across rounds or languages. (#324)
- **A check across two sources through nested numbers**: when a total was kept as a field inside one fact object (for example `facts.raw_totals.total_email`), the builder did not follow it back to its table, so a check of two numbers from one source was not seen. It now follows these paths too. (#325)
- **A rule that says "sum" but compares parts**: when the message of a rule says a sum ("Email + WA does not match ..."), but the condition compares one part with another part or with the total, the draft goes back to the model once. It is asked to add the two parts and compare the sum with the total of the other source. If the other source is not clear, it must not make one up, but say so in the opening sentence and ask you once. A condition that adds the parts itself, or a fact whose name already holds both parts, is accepted. (#325)
- **No question about something you already said**: a question that only asks you to confirm the role of a kind of file (deck, Excel, CSV) is dropped when your message already states that role, for example "same layout as last month's deck". Other questions, such as which sheet or where to send, stay. The builder's prompt also tells the model to read your message before it asks. (#325)
- **An honest question when you ask for a file but nothing makes it**: when you ask for an output file ("plus a summary file", "save to CSV") and the draft has no step that writes files, the builder now asks one question that says the result only shows in the run result, and asks which format and which folder you want. It works for a new agent and for a change. An input file ("the Excel file of the CRM summary") does not count. (#325)

### Not done yet

- We did not measure on a real model how well it follows the new lines for one entry per segment with a spelled-out title, or the shorter helper sentence. The tests only show what goes into the request and what is saved, not how a model writes the titles.
- A request such as "show me which checks you do" is still not handled.
- A deck without marks still needs your answer. The builder does not write a template map by itself, and it does not write a step that makes the output file by itself: it only asks, because the format and folder are your choice.
- The check on a run only covers a deck we know has no marks. Because `replaced` only means that a deck with that name was overwritten, we cannot tell more from it.
- The new check for a rule that says "sum" only works when the message of the rule writes the sum (`A + B`). A check across two sources whose message does not write the sum is still judged only by where the numbers come from.
- A small model can still vary from run to run, so a draft can differ between two tries.

## [0.4.1] - 2026-12-05

The app and Put it online run graphrt 0.12.1 (unchanged).

### Fixed

These come from the fourth retest of the builder. The checks catch the cases we found. They do not promise that every draft is right, and a small model can still vary from run to run, so test an agent before you rely on it. We did not call a model for these changes, so we have not measured how much they change what a real model writes.

- **A run that looked fine but read an empty result**: a draft could save its numbers as a named query and then read them from the place where only the step's own closing `sql` puts them. The run then went through with empty facts, the deck had no country rows and a rule message read "No country data was found for ." The builder now compares every read of a SQL result with what the DuckDB plugin really gives, before you see the draft, and sends a wrong one back to the model with the two ways to fix it. The trial run on your example files does the same with what each SQL step really returned, and says so when a rule that guards empty data fired. The empty `facts.month` in that message came from the same cause. (#321)
- **A rule over empty data stops the run**: in graphrt only `on_fail: error` stops a run. `on_fail: output` shows the flags and goes on, and the builder's own report example used it, so drafts copied it. When every error rule of a step guards empty data, the app now writes `on_fail: error` itself. When such a rule sits in one step with another error rule (for example a total that does not match), the draft goes back to the model once to split them. Warning rules are left as they are. For the drafts this covers, a run with empty data should stop instead of finishing with flags; other ways to write the rule are not covered. (#321)
- **An approval or a rule that was only noted is asked for again, then reported honestly**: when you asked for an approval first, or for text without semicolons, the model sometimes left the agent as it was, added a line to the list of requirements and the reply said the requirement was done. The builder now checks the new agent for an approval step (or for the semicolon check) and asks the model once more with the exact shape to write. If it is still missing, the reply says that the requirement was only noted, that the agent still runs without asking you to approve, and asks which step the approval should come before. A request to remove an approval is not treated as an ask. (#322)
- **New queries stay with their step's files**: when a step already keeps some of its queries in files, a new query of four lines or more now goes to a file too, instead of staying inside the workflow next to the others. Steps with no file query and the six-line limit are as before. (#322)
- **Moving line breaks is not a change**: the list of changed files compares what a file means: SQL by its words, instruction files by their lines without outer spaces, and workflows as the parsed document. Three SQL files whose line breaks moved are no longer shown as changed. (#322)
- **A check across two sources is found when the totals are subqueries**: the totals of two sources were taken from one closing SELECT (`(SELECT sum(...) FROM ...)`), so the builder saw "several sources" and said nothing. It now follows each subquery's own FROM, so two numbers from one source are sent back to the model, which is told to use a second source or ask you. (#322)
- **Block titles and counts in a report**: titles were the sheet's block labels (for example `AuroraRun.id`) and the count of blocks was written as a number of countries. The builder now asks the model for a readable title (brand and country in words) and not to state a count of entries as countries or segments unless the data gives it. This is a line in the request to the model, so how well a real model follows it is not measured. (#322)
- **Text in the language you ask for**: when you write in one language and ask for the text of the report in another ("Narasinya Bahasa Inggris", "write it in English"), the model's instruction files and the builder's coverage sentence now use the language asked for. A leftover `{{#context#}}` in a report prompt with no `context` setting is sent back to the model. (#322)
- **An honest answer for "add Vietnam" when nothing filters**: when no filter limits the list of countries, the reply says that nothing was changed because every value in your data is already counted, Vietnam too when the file has it. It no longer says that the steps do not mention it, and the model is not asked to write a filter. When the SQL does list values, the old message and the new ask are as before. (#322)

### Not done yet

- A request such as "show me which checks you do before the text is written" is not handled: the builder cannot tell from the document with enough confidence whether it was made, so it is neither made nor reported.
- The new ask for an approval depends on the model writing the step. If it does not, the reply is honest but the approval step is not there.
- We tried these changes on stored drafts and scripted conversations only. The effect on a real model (readable block titles, an approval really made) has not been measured.

### Changed

- **Internal (releases)**: macOS can be added to a release that is already published, from CI, when the macOS runner was not available in time. A failed Apple time-stamp during signing is tried again up to three times. Nothing changes in the app. (#320)

## [0.4.0] - 2026-12-05

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **Agents made by the builder can be a project folder**: when the builder makes an agent with long SQL or long instructions for the model, it keeps them in separate files (`metrics/*.sql`, `rules/*.md`) next to the workflow, the way a project made with the `graphrt` CLI does, and says so in its first reply. The Source tab lists the files. Small agents stay one document. A chat change names the files it touched (in the reply and in the version history), writes them to the project folder at once, and Undo and Redo bring the files back too. If you edit a file in the folder by hand, your edit is kept and the builder starts from it. A project over 120 KB is not sent to the model; the reply says so. (#310, #314, #315)
- **Edit and export an agent's files**: in the Source tab, a SQL or instruction file can be edited and saved as a new version. The save is refused when the agent or the file changed meanwhile, when the file is empty or too large, or when graphrt cannot read the result. *Export project (zip)* saves the project as a zip that Import reads again; the zip has no example data, but the SQL may name your clients. (#318)
- **Split an older agent by chat**: saying "split it into files" gives an agent that is one document a project folder, and "put it back in one document" takes it away. Nothing is split by itself. An imported project is never taken apart. (#318)
- **Let the builder change an imported project's files**: on an imported agent's page, one tick lets chat changes (and Undo and Redo) be written into the project's own SQL, instruction and workflow files. Off by default. Comments in a workflow file that has to be rewritten are not kept. Without the tick, changes stay in the app and the reply says so once. (#316)
- **SQL files are part of an imported agent's versions**: a SQL file named by a `duckdb.query` (`file:`) is read into the saved agent like an instruction file. Editing one `.sql` file makes a new version ("Updated from the project folder"), and Undo, Restore and paused runs use the SQL that version had. Static config CSV files also count as a change, but they are still read from the folder at run time and are not copied per version. (#312)
- **Ready-made agents that use another plugin**: a plugin's ready-made agent can name the other plugins it needs (`uses_plugins` in `graphrt-agents.json`, for example the 3D short video agents of the Short Video plugin need Three Render). On *New agent* such a card says which plugin is missing and has an *Install* button that opens the same install approval as the Plugins page. Once the plugin is installed the card becomes a normal *Ready to use* agent. Until then nothing is made. (#317)
- **A switch for the plugin search**: in Settings, Privacy and data, one switch (on by default) turns off the builder's question to the plugin marketplace. When it is off nothing is sent and the builder matches words on this computer, as it does when the marketplace cannot be reached. A new page, `docs/privacy.md`, says what is sent (the request shortened to 300 characters, with emails, links, file paths and long numbers removed), where it goes, and that the marketplace's web server keeps the IP address of every request in its access log for 7 days. (#309)
- **A version keeps its newest 100**: an agent keeps its newest 100 versions and its first. A version that a release, a chatbot's saved settings, the online copy or a running or paused run still needs is never deleted. (#318)

### Fixed

- **Six gaps left by the last builder retest** (#313). These checks catch the cases we found; they do not promise that every draft is right, and a small model can still vary from run to run, so test an agent before you rely on it.
  - A message that adds something ("add Vietnam", "tambah") may not narrow the SQL: a new filter, or a filter that drops the old values, is sent back to the model. A value in the filter is also compared with the values in your example CSV (CSV and TSV only, not Excel or Parquet), and the model is told the shape that fits (for example the short code), never a cell value.
  - A revision's SQL is tried again on your example files (up to 25 MB, 60 seconds, no model). The agent keeps the paths of those files, not copies. Agents built before this have no paths and skip the trial, and a moved file gets a sentence that the trial was not done.
  - A rule that reads `facts.<name>` must name a value the query really returns.
  - The sentence about what a report covers is in the language of the job, appears once per step and no longer gives the "recipients, conversions, sales" example.
  - A rule that compares two numbers that come from the same single source is sent back, with a request to use a second source or to ask you.
  - Questions your files or inputs already answer (which file is which, which month) are dropped before you read them. Questions about the channel stay. The limit of 3 questions is applied first, so a dropped question can still use a slot.

### Changed

- **Online deploy is refused for an agent that reads config CSV files**: the checklist and Put it online say, in plain words, that the config files cannot go with the agent, and that the agent still runs on this computer. We tested this with graphrt 0.12.1: a bundle's config and SQL assets are not unpacked on the online runtime. SQL written inline in the workflow is kept and can run online. A DuckDB step online also needs the server's `DUCKDB_ALLOWED_DIRS` set, otherwise it asks for setup, even for SQL without a file. We have not looked at that on the Desktop side. (#312)
- **Studio (not the desktop app)**: the Source tab buttons for editing and exporting are hidden for a viewer. The Studio server also refuses to save a file or export a project unless the person is an operator or an owner. This is for Studio only, not the desktop app. (#318)

## [0.3.4] - 2026-12-04

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **The builder suggests plugins from the marketplace**: when you describe a job, the builder now asks the plugin marketplace which plugins might fit and offers them as options, instead of listing every plugin it knows. It uses one only where it really fits and uses none when none fits. It never invents a web address or IP that nobody gave it. If the marketplace cannot be reached, it falls back to matching words, as before, and you see no error. Only your request is sent, with emails, links, file paths and long numbers removed first. (#304, #305, #301)
- **New agent starts with a choice**: *New agent* first asks how you want to start: import a project, build it by hand from an empty agent (no AI needed), or describe it to the AI. (#293)
- **Clearer Import page**: Import shows the steps (Project, Check, Import), a larger drop area for a zip, short notes on the side and a clear state for loading, errors and done. (#306)

### Fixed

- **The builder remembers what you asked for**: each agent keeps a short list of what you asked when you built it (when it runs, how many items, the style of what it writes, where the data comes from, how it sends) and every chat change is told it, so the schedule, the amount and the style are much less likely to drop out after a few revisions. A note can still be lost in a single turn, so check the saved list after a change that matters. A requirement changes only when you change it, and the reply says which one. The agent's language is part of that list: it comes from how you wrote the job and changes only when you ask for another language by name. (#299)
- **A question or a complaint in the builder chat is answered, not turned into a change**: "why does it say this?" or "what is this file for?" gets an answer, or a question back, and the agent stays as it is. A change touches only what you asked for: an approval step or an input you did not ask to remove is put back, and when it cannot be kept the change is not made and the reply says why. The builder no longer asks what your example files or the inputs of a run already answer. A short reply such as "yes" is read against the latest messages of the chat. (#299)
- **Drafts are checked before you see them**: a draft that leaves template code in the text people read, uses an invented address (a bare IP number, localhost or an internal name) or has a schedule that differs from what you asked is sent back to the model to be fixed. This catches these mistakes only; it does not promise that the data steps (such as SQL) will run, so test an agent before you rely on it. (#298)
- **Schedules asked for in chat are saved**: a date of the month such as "on the 3rd of every month" is saved as that schedule, and the reply tells what was saved. What a schedule cannot hold (the 2nd working day, dates after the 28th) is refused with a reason instead of quietly becoming the 1st. Changing only the time of an existing schedule by chat is not reliable yet, so check the schedule after such a change. A change that only touches the schedule no longer ends in "No changes were needed". (#302)
- **When the model fails, you are told which one and what else you can use**: a failed call names the provider and model, says so when it is a quota or credit problem, and lists the models of your other connected providers. The builder does not switch model by itself. (#301)
- **A project zip with links inside is no longer refused**: links in a zip are left out and the rest is imported. (#303)
- **New agent in Graphrt Studio**: the page says the agent runs on the team server, not on this computer. (#295)

### Changed

- **Internal (Graphrt Studio)**: lists show the last answer at once and refresh in the background, with grey placeholders instead of spinners (#296); the browser tab has the Graphrt icon and the team name (#294); Import accepts an uploaded zip or a public GitHub link (#297); the team database opens in a mode that works on the team's network disk (#300). The desktop app is not affected.

## [0.3.3] - 2026-12-04

The app and Put it online run graphrt 0.12.1 (unchanged).

### Added

- **Plugin versions, betas and withdrawn versions**: when the plugin marketplace has more than one version of a plugin, its page lists the earlier and beta versions (with a Beta badge) and the withdrawn ones (struck through, with the reason, no button). *Use vX* asks once and installs that version in place; a withdrawn version is refused. A withdrawn or deprecated plugin shows a notice on its page and a small badge on its card. Typing in the plugin search also asks the marketplace; without the marketplace the page filters its own list as before. (#266)
- **Download counts on plugins**: cards show the number of downloads and the plugin page shows the total and the last 30 days. (#271)
- **Publisher pages**: the publisher name on a plugin page opens a page with the publisher, whether it is official or reviewed by Graphrt, its plugins and their downloads. (#275)
- **The builder asks where your data comes from**: a job that works on a list (invoices, orders, bills) without saying where the list comes from now opens with that question (paste it, a CSV or Excel file, email, an API, a spreadsheet, WhatsApp) instead of assuming it; when you say you paste it, the reply only confirms that in one line, and when you name a source it uses it. A job that says not to send (*jangan kirim*, *do not send*) is no longer offered a WhatsApp or Email step. (#282)
- **Report jobs read summary tabs made of blocks directly**: a tab whose header comes back for every brand or store is read by one step of the Excel and CSV plugin (`extract_blocks`) instead of SQL, and the report must cover every block. SQL written for report jobs is checked against the real columns of your files before it runs, and a failed query is sent back with those columns. (#286, #288, #291)

### Fixed

- **Schedule dialog: the agent's own name, inputs and saved schedule**: the dialog used to show the Maps demo for every agent and saved those values into the schedule of whatever agent was being scheduled, so the scheduled runs of any other agent failed with a missing input. It now shows the agent's name and one field per input that agent has, saves only those, opens with the schedule the agent already has, updates that schedule instead of adding a second one, and pauses it when you pick By hand. (#270)
- **Report jobs are checked against the files you attached**: a draft that reads a sheet through the wrong workbook, names a column no attached file has, or lets personal data (emails, phone numbers, also found by what the cells hold) reach a model without a check is sent back with what is wrong; a draft gets one file input per attached file, empty facts stop the run, and the personal-data check covers every row a model reads. Block-shaped summary tabs are explained and split by the app, and header rows under a title are found. A reply without a workflow document is asked for again and no longer uses up a repair round. (#267, #276, #283)
- **The app no longer stops when its output is a closed pipe**: logging used to panic when the app was started from something that closed its standard output or error. (#290)

### Changed

- **Internal: the same builder can now run in a browser** (Graphrt Studio). The app's core was split from the desktop window and its secret storage went behind one interface; the desktop app keeps using the system keychain and works as before. (#280)

## [0.3.2] - 2026-12-03

The app and Put it online run graphrt 0.12.1.

### Added

- **Told about a new version right away**: the app checks for updates every few hours by the clock, also while its window is closed and the computer slept in between, and again soon after the window comes back. When a version is found (with automatic download off) or is ready to install, a small card says so with **Restart to update** and **Later**, and a system notification says the same; it can be turned off in Settings › Notifications › *A new graphrt version*. Before, the only check after start-up waited six hours of awake time with the window open, and nothing told you outside the window, so a new version showed up only in Settings.

### Fixed

- **Importing a project with rule checks**: a project whose workflows use `rule-check` steps (declarative checks of values, as in report jobs) now imports and runs; before, the app did not know that step and the import stopped at Check. (#250, #261)
- **GitHub copies that never became an agent no longer pile up**: Import › From GitHub removes its copy when Check cannot read it, when you go back to choose another project or copy another repository, and when you leave the wizard; copies left behind (the app closed mid-import) are removed at start-up once a day old. A copy an agent or an installed plugin reads from is never removed.
- **"What's new" reads like a page**: the release notes in Settings › Updates show headings, lists, bold text, code and links instead of raw Markdown (`###`, `**`), in a box that scrolls. Links open in the browser, only web addresses become links, and pull request numbers like (#248) link to the change. Nothing in the notes is ever treated as HTML.
- **macOS: updating graphrt opened from the disk image**: instead of failing with "Read-only file system (os error 30)", the app says to move graphrt to the Applications folder first, open it from there, then update, and does not download an update it cannot install.
- **AI model setup opens in a popup**: Add key, Replace key, Connect and Edit on Connections › AI models (OpenAI, Anthropic, Google Gemini, DeepSeek, Azure OpenAI, Amazon Bedrock) open one popup with the provider's name, a short hint, labelled fields and Cancel / Save key or Check and connect at the bottom, instead of a form growing inside the card. The cards keep one height, one line of description and their buttons in one row; a tall popup (Azure OpenAI) scrolls inside, and what Azure or AWS refused is shown in the popup, which closes once connected. Escape, the close button or a click beside the popup cancel it. (#260)
- **Popups have a teal edge**: every popup (Connect, AI model keys, Schedule, Share, the welcome tour, knowledge connectors, WhatsApp pairing, crash reports, the live browser view) gets a thin border in the brand teal, in the light and the dark theme. (#260)
- **The rest of an Indonesian agent is Indonesian too**: the steps and buttons the app itself adds (the question before sending and its Approve / Skip buttons, "Keep the first part of what was found", a chatbot's reply and hand-over steps, a step the model left untitled such as "Ask me before continuing") follow the language of the job; English jobs are unchanged. (#252)
- **Changes typed in the chat no longer add a question before a read-only lookup**: like a new agent, the builder proposes trusting the host once instead; questions the agent already had stay. A lookup on a well-known public API (Google, Wikipedia, Open-Meteo) gets the Trust proposal instead of a repair round. (#252)
- **Fewer "could not write a working agent" with small models**: shapes gpt-4o-mini kept repeating after every repair request are now mended by the app (graph references inside a text template, an iteration body wired from its container or leading out of it, dotted or numbered selectors, a question edge without its action, a text with a colon breaking the document), invented `example-…` addresses are sent back like `api.example.com`, and a selector that names no step is explained in plain words. Measured on the owner's Indonesian job and its follow-up change: builds 6/6 and follow-up changes 6/6, Indonesian 3/3 each (#252)

### Changed

- **Plugins come from the plugin marketplace**: the plugin catalog is read from plugins.graphrt.com and checked with the same code as the graphrt CLI (a signed head that has not expired and never goes back in time, and files that match it); a plugin version that was withdrawn is never listed, so updates skip it. When the marketplace cannot be reached, the app uses the static catalog as before. (#264)
- **An older plugin catalog is refused**: a signed catalog that is older than the newest one the app has seen is not accepted (it could bring back a withdrawn plugin version); the saved copy is used and the error shown. (#257)
- **Graphrt runtime**: the app and Put it online run graphrt 0.12.1.

## [0.3.1] - 2026-12-02

The app and Put it online run graphrt 0.11.0.

### Added

- **The builder speaks your language and asks instead of guessing**: a job written in Indonesian gets the builder's reply, the agent's name, step titles, approval texts and the prompts of its model steps in Indonesian, so what the agent writes is Indonesian too; changes typed in the chat keep that language (technical names such as `WEBSITE_URL` stay as they are). When a job reaches out to people without saying through which app, or names one that several plugins cover (WhatsApp Web and WhatsApp Cloud API), the builder asks which, with how they differ, instead of picking one; it also asks about each key a step needs. A draft that still does not work after the fixes ends with the builder's own explanation and a question in your language instead of a dead end. (#248)
- **Import a project from GitHub**: Home › Agents › Import has *From GitHub* next to *From this computer*. Paste `https://github.com/owner/repo`, `owner/repo` or a link to a branch or folder (`…/tree/main/projects/sales`), optionally pick a branch and a folder inside the repository; the app makes a shallow copy in its data folder and goes on to the same Check and Import steps. Private repositories use the GitHub sign-in already on the computer (Git's credential helpers or the GitHub CLI); the app never asks for a token and stores none. Nothing from the repository runs while it is copied (no hooks, submodules, LFS filters; symbolic links stay plain files). A wrong address, a missing sign-in, a missing branch or folder, a repository without graphrt.yaml or workflow files, a missing Git or no network each get a plain message, with Git's own words underneath.
- **A clearer Import page**: one wizard card with the same "Step 1 of 3" progress bar as the welcome wizard, a clear loading line while the project is copied or read, errors inside the step they belong to, and Back / Import at the bottom of the Check step.
- **Plain settings in Needs**: a value an agent needs that is not a secret (a website address, a city) is typed in a visible field and saved with the agent as a new version, not in the keychain. A website the job already names is filled in by the builder. (#248)
- **Plugins built for each computer**: a catalog plugin with native parts (such as DuckDB) can publish one build per platform, and the app installs the one made for this computer (Windows, macOS on Apple silicon or Intel, Linux on x64 or Arm), checked like every plugin download. When there is no build for this computer the install stops and says which platform is missing and which builds exist (#242).

### Changed

- **The app and Put it online use graphrt 0.11.0**: AI steps with backup models now switch even when the main model has settings only its own service knows (graphrt#265), and Claude Haiku 4.5, Sonnet 4.5 and 4.6 no longer refuse a step that sets both temperature and top_p (graphrt#266). The graphrt crates are pinned to the `v0.11.0` tag.

### Fixed

- "Setiap jam 10 pagi" / "every day at 10 am" schedules the agent daily at 10:00 instead of every hour, and the schedule sentence follows the job's language. (#248)
- New agents no longer get a question nobody asked for before a read-only lookup ("Confirm business scraping"): the builder proposes trusting the host once instead. Finding businesses uses Google Places with its key, which shows in Needs, instead of an invented scraping address. (#248)
- **Plugin runtime download behind a VPN or DNS filter**: the one-time Node.js download failed with "error sending request" on computers whose VPN, proxy app ("fake IP" mode) or DNS filter answers with private addresses, while the AI models still worked. That download comes only from the pinned nodejs.org address and is checked against its pinned checksum, so it now connects wherever the computer's DNS points. Failed downloads now say the full reason (for example a DNS, connection or certificate error) instead of only "error sending request" (#246).
- **Plugin installs and updates behind a VPN or DNS filter**: the official plugin catalog (its GitHub release hosts) now downloads on computers whose VPN, proxy app or DNS filter answers with private addresses, like the plugin runtime. The catalog index is signed with a built-in key and every plugin, skill and detail file is checked against the sha256 in it; other hosts still need public addresses, and a refused one says why (#247).

## [0.3.0] - 2026-12-01

The app and Put it online run graphrt 0.9.0. macOS users move up from 0.2.0 (there was no macOS 0.2.1).

### Added

- **Import a Graphrt project from a folder**: Home > Agents > **Import** turns a project made with the graphrt CLI (`graphrt.yaml`, workflow files, prompt files, its own plugins) into an agent. The check shows the main workflow, the workflows it runs, the plugins it brings, the credentials it needs and every problem in plain words, before anything changes. Project plugins run after you approve them and stop when their files change until you approve again. Credentials go to Connections, or are read from the project's private credential file when you allow it (the file is not copied). The folder stays the source: before every run the app reads it again, and a changed workflow becomes a new version (also **Reload from folder**). JavaScript `code` steps now run in the app (embedded QuickJS, no files or network). See docs/import-project.md. (#231)
- **Python plugins in imported projects**: a project plugin that declares its Python environment is prepared during the import; the Python build and the locked packages are downloaded once and kept in the app's data folder. The approval of a project plugin also covers its lockfile and the code under `python_path`. `model:` in `graphrt.yaml` applies to every AI step when it names a provider the app connects, and settings the app does not use are listed with the reason. (#232)
- **Azure OpenAI**: Connections > AI models has an **Azure OpenAI** card for your resource's endpoint, key and deployment names. **Check and connect** asks Azure first and says in plain words what is wrong before anything is saved. Every deployment becomes a model the steps can pick, and an optional embedding deployment lets a knowledge base search with Azure OpenAI. The app uses Azure's v1 API, so no API version is needed (an optional one sits under Advanced). (#223, #225)
- **Backup models**: an AI step's model settings have **Backup models** from your other connected AI services, in order. When the main model's service is down or too busy, the step asks the next one and the run says which one answered. A wrong key or a refused request never switches, and a step that already started answering stays with its model. (#227)
- **Amazon Bedrock**: Connections > AI models has an **Amazon Bedrock** card for Claude and the other models of your company's own AWS account: AWS region, access key and model IDs (Claude Haiku 4.5 and Sonnet 4.6 by default). **Check and connect** asks every model one tiny question and says in plain words what is wrong (a wrong key, a model the key may not use, an unknown model ID) before anything is saved. Every model becomes one the steps can pick, as a main or backup model. Online it goes to Fly.io and Google Cloud with graphrt tools that list Bedrock (graphrt#258); AWS Lambda cannot take the key, so the app says so before anything is created. (#240)

- **Put it online on Google Cloud**: Cloud Run in your own project. **Sign in with Google** opens the browser (no key file), Review lists your projects with whether billing is on and a region, Jakarta first. The agent scales to zero and gets its own `https://….run.app` address. When Google Cloud refuses, the app says why in plain words with a button that fixes it. Pause, resume, going back to an earlier version and taking it offline work as on Fly.io, and **Sign out** in Connections removes the sign in. (#195, #217)
- **Put it online on AWS**: AWS Lambda behind its own `https://….on.aws` address, costing nothing while nobody asks. Connect with a profile already on this computer (`~/.aws`) or an IAM user's access key; the app shows the smallest policy that user needs, with **Copy policy**, and checks the key with AWS before saving it. (#197, #201)
- **Chat page, phone and notifications for agents online**: an online agent can have a chat page (with a chat bubble for your website), be followed from your phone, send notifications and let waiting requests answer themselves when their time runs out, on Fly.io, Google Cloud and AWS. (#171, #196, #201)
- **More goes online with an agent**: knowledge of any size, helper agents, spending limits, memory, backup models with their services' keys, and agents that use Azure OpenAI or DeepSeek. Put it online downloads graphrt 0.9.0 for this, and says before anything is sent what an older custom server image cannot run. (#185, #188, #205, #213, #225, #230)
- **Update the Graphrt of an agent online**: the agent's online page says which graphrt it runs and offers **Update** when the app brings a newer one, after saying in plain words what changes for that agent. The new version starts next to the old one: one that does not start leaves the old one running, and one that stops answering is replaced by the old one again. An agent on your own server image is left as it is. (#229)
- **Test & release**: the agent's **Test & release** page (it was History) holds test questions with what a good answer says, or **Suggest questions** drafts them. **Check the agent** runs every question the way the agent really runs and shows how many answers are good and why. **Release version N** needs a passing check (**Release anyway** asks for a written reason), and **Go back to this release** puts an earlier one in use again, online too. (#178, #191, #193)
- **What this agent can do**: the Steps tab has cards for long conversations (older parts are shortened or summarized), remembering conversations and customers (a **Remembered** tab on the Learned page, with **Forget this person**), asking other agents for help, and a spending limit per run in money or tokens. Runs show the helpers asked, what was remembered and what was spent. (#199)
- **Build agents together with your team**: **Share** an agent with a team, and everyone in it can open and edit it with you. Changes appear live on every computer, round avatars show who else is in the agent, invite links let people view or edit, and changes made offline are merged when the connection is back. **Settings > Team server** uses Graphrt's server (`https://collab.graphrt.com`, sign in with Google) or your company's own. Without a team server nothing changes. See [docs/teams.md](docs/teams.md). (#183, #190, #194)
- **Knowledge that keeps itself up to date**: **Connect a source** links a website, Notion, Google Drive, SharePoint or OneDrive, or an API of your own apps, synced on a schedule you pick or with **Sync now**. Each sync reads only what changed and removes what was deleted at the source. Sign-ins are read only and tokens stay in the system's credential store. (#180)
- **Indexing results and Test retrieval**: a knowledge base shows every indexed document and its passages, and **Test retrieval** shows the passages an agent would get for a question, best first, searched exactly as agents search. (#179, #185, #202)
- **Choose how documents are cut into passages**: passage size, overlap, where to cut and whether a heading starts a new passage, under **Advanced settings**, with **Index again**. Agents exported as a `.grt` file carry the knowledge bases they use with these settings. (#179)
- **Telegram for chatbots**: paste the token from @BotFather and the chatbot answers customers from this computer, with no server and no open port. Chats land in the Inbox, and your replies go out in Telegram when you take a chat over. (#174, #177)
- **Slack for chatbots**: the chatbot answers direct messages and mentions through Socket Mode from this computer, so it also works behind a company firewall. (#186)
- **WhatsApp Business and Microsoft Teams for chatbots that run online**: both deliver messages only to an address on the internet, so the chatbot answers from its online copy. The chats show in the Inbox, and taking one over stops the online bot for that person. (#186, #196)
- **Your personal WhatsApp for a chatbot**: after linking WhatsApp with the QR code, one switch lets a chatbot answer new chats while the app is open; group chats are left to you. (#174)
- **Plain words when a message did not arrive**: the Inbox says when a customer blocked the bot, a token was refused, the 24 hour window closed or there was no internet. (#174)
- **Phone access**: follow and answer the agents that run on this computer from your phone, paired by scanning a code, over the same Wi-Fi, your own Tailscale or a tunnel of your own, with notifications when a run fails or waits for you. A paired phone can only read runs and answer requests. See [docs/phone-access.md](docs/phone-access.md). (#173)
- **Files and pictures in a chat**: a chatbot can read the PDF, Word, Excel, text files and pictures people send it (up to 25 MB each, 8 per message) and hand files back as download cards, in Try it and in the Inbox. Runs list the files they make. You can attach files to your own reply in the Inbox. Every conversation keeps its own files, a file's type is read from its content, location details are removed from photos, and leftover files are tidied up. (#157, #160, #164, #168)
- **Cards, charts, tables and diagrams in chatbot conversations**: the chat view and Try it draw the blocks a chatbot returns; text channels such as WhatsApp get a tidy text version, with numbered choices a reply of "1" can press. Agents can also show Mermaid diagrams (UI Render 0.2.0, `show_diagram`), drawn as text-only pictures. (#143)
- **Dark mode**: the whole app follows your computer's light or dark setting, or keeps one look under **Settings > General > Appearance**. (#143, #161)
- **Ready-made agents from a plugin**: a plugin can ship a finished agent, such as "Make an invoice"; one click makes it and opens its test form, with no AI model involved. (#162)
- **Lists as rows**: when an agent asks for a list, the test form shows one row per item with a field per column. (#162)
- **Errors in plain words, in your language**: when a plugin or a step fails, the app says what went wrong and what to do next, with a button to the place that fixes it; the original message stays in view. (#172)
- **See what an agent wants to send or pay before you allow it**: the approval card marks **Moves money** or **Sends to people** and lists what will be paid or sent, field by field. (#216)
- **Let a plugin tool run without asking**: a plugin's page lists its tools that pay, send or change something under **Asks you first**, and you can untick one. (#216)
- **Skills and learning**: change the wording of a skill written in the app, see what the safety check found, get suggestions from runs and turn notes into a skill. A run's result shows the agent's answer, and real runs and chatbot replies can be rated. (#169, #170)
- **Find the file a run made**: the result names a file a run created, with **Open file** and **Open folder**. (#159)

### Changed

- **Put it online uses graphrt 0.9.0**: the app downloads the graphrt 0.9.0 tools, so agents put online run graphrt 0.9.0, with the Gemini tool name fix (graphrt#241). The graphrt crates are pinned to the `v0.9.0` tag instead of a commit. (#237)
- **Agents ask before a tool sends or pays**: the app runs the Graphrt 1.0 runtime. A "Run an agent" step stops and asks you before it calls a plugin tool that sends something to people or moves money, even when the step does not list that tool. A step that runs after an approved "Ask me before continuing" step does not ask again. Put it online always sets an API key for the server. (#214, #219)
- **Only a release goes online**: Put it online and the agent file for your own server take the release in use; an agent without one must be released first. Changes saved on the chatbot screen are now agent versions, so they can be released. (#178, #191)
- **Chatbot replies are checked against your facts**: before a customer reads a reply, its claims (prices, times, counts and claims without numbers) are checked against what you told the chatbot and the knowledge it used, here and online. (#203, #218, #224)
- **Building agents with a small model on this computer**: with Ollama and a model such as llama3.2, the model fills in a short plan and the app writes the steps, so writing, lookup, plugin and chatbot agents come out valid. Chatbots also build on the first try with gpt-4.1-mini and answer in the customer's language. (#166, #176, #187, #189, #192, #203)
- **Gemini's default model is Gemini 3.8 Flash**: Google no longer serves `gemini-2.5-flash` and `gemini-2.5-pro` to new keys, so new agents on Gemini start on `gemini-3.8-flash`. (#230)
- **Knowledge search finds answers by meaning, across languages**: with OpenAI embeddings, an English question finds the Indonesian passage that answers it, and common words no longer count as matches. (#207)
- **Ollama in Connections**: the card checks whether Ollama runs and has models before it says so, the best installed model becomes the default, and Ollama counts as connected only once it is the default. With no model connected, Connections shows how to connect one instead of an error. (#154, #158, #163, #166)
- **Plugin setup asks only for what a plugin needs**: settings with a sensible default are not asked for, every setting has a name and an explanation, and folders and files are chosen with a picker. (#159)
- **Graphrt runtime**: the app runs graphrt 0.9.0. (#228, #230, #232, #234)

### Fixed

- **Spending of runs that switched to a backup model**: the Run result counted every call at the main model's price. A call a backup model answered now counts at the backup's price (a step with calls on both is split by its calls). (#240)
- **Gemini takes tools with any name**: an agent on Gemini whose tool names Gemini refuses (a name that starts with a digit, for example) now works: graphrt sends Gemini an accepted name and maps its calls back (graphrt#241). (#234)
- **A plugin that stops answering says why**: a plugin step that times out now says whether the plugin was still running, whether the request reached it and what it last wrote (graphrt#214). (#222)
- **A word the question shares with a short passage no longer outranks the answer** in hybrid search (graphrt#213). No indexing again is needed. (#221)
- **PDF sections become their own passages**: numbered headings such as `7. Keluhan`, `2.1 Payment terms` or `Pasal 3 Pengiriman` now start a new passage (graphrt#203). Documents cut the old way show **Needs indexing again**. (#211, #215)
- **Agent files run on servers with their own settings**: a `.grt` file made before the graphrt tools were downloaded works on servers with their own OpenAI endpoint, and agent files name the settings a server must give them. (#209, #215)
- **Online runs stopped at their spending limit say so** in plain words, and runs from your own server show when they ran. (#206, #212)
- **Chatbots never leave a customer without an answer**: a bot turn with no reply no longer leaves the chat waiting, and a message sent while you held the chat is answered after you hand it back. (#177, #184)
- **New agent builds chatbots, chains and teams** instead of opening a sample screen. (#181)
- **Attaching knowledge on the chatbot screen works**, and the chat page shows the chatbot's name. (#198)
- **The answer you chose is named in words**: after an "Ask me before continuing" step, the run says which button you pressed, not its internal id. (#175)
- **Indonesian in the test form and approvals**: list columns, approval data and the "(opsional)" mark use Indonesian words when the app is in Indonesian. (#167)
- **Builder and test form**: a build that fails says what to try instead of a technical error, the test form shows the new starting values after a change, approval data shows as a short list, Enter sends a builder message, building with the free AI on this computer no longer fails on a wrong provider, and plugins install on Linux without a password keyring. (#159, #166)

### Security

- Dependencies with advisories updated: `cookie` 0.18.3 (RUSTSEC-2026-0594) and `curve25519-dalek` 5.1 (RUSTSEC-2026-0620). (#208, #210)

## [0.2.1] - 2026-11-27

Agents can now be taught your way of working with Skills, remember what you correct, and chatbot answers show which file and page they came from.

### Added

- **Skills**: teach your agents how you do things, like your refund rules or your tone of voice. The new **Skills** page shows your skills and the ones in the catalog. A skill is only instructions: it never runs code, and it may use a tool only if you allow it. (#132)
- **Add a skill from the catalog**: a short wizard shows what the skill is for, lets you tick which tools it may use (nothing is ticked for you, and a ticked tool asks you first every time unless you choose otherwise), shows what the safety check found, and then lets you pick the agents that use it. An update shows what changed and asks again what it may use. (#132)
- **Create your own skill**: say what the agent should do in your own words, or paste a conversation that went the way you want. Your AI model writes a draft, you read and change it, and it then goes through the same checks as a catalog skill. Without a model you can write it yourself. (#149)
- **What this agent learned**: every agent has a **Learned** page with the short notes it picked up. After a run you can say it was not what you wanted and what should be different; that becomes a note waiting for you. A note is used only after you approve it. Notes that nobody verified and notes that are high risk (sending, money, approvals) are marked and say why. You can change, stop using or delete a note, add your own, apply one person's note to everyone, and forget a person. Passwords and keys are hidden before anything is saved. "Learn automatically" is off unless you turn it on. (#133)
- **Runs show what a step used**: a step's details say when it used notes the agent learned ("Used 2 notes it learned", with a link to them), and name the skill and the tool in plain words when a skill could not use a tool you allowed, for example because its plugin was removed. The run goes on without that tool. (#134)
- **Sources under chatbot answers, with PDF pages**: when a knowledge base has "Always show the source in answers" on, a bot reply lists the files it used, and for PDFs the pages ("menu.pdf · p3, p12"), in Try it and in the chat view. "Test a question" on the Knowledge page shows the page too. Files added before this update are named without a page until they change and are read again. (#122, #137)
- **Plugins that need a newer app say so**: when a plugin in the catalog needs a newer Graphrt Desktop than yours, its card and page say "Needs Graphrt Desktop 0.3.0 or newer" with a way to update, and Install is off until then. An installed plugin keeps working; only its update waits. Installing such a plugin from a folder or archive gives the same plain message instead of a technical error. (#151)

### Changed

- **HTTP request time limits now apply**: the `timeout: { connect, read }` you set on an HTTP request step used to be ignored, so a slow site could hold the step until the step's overall time limit. It now applies: a site that does not connect or answer in time fails the step (and its "When this step fails" settings take over). (#153)
- **Approval time limits use graphrt's own fields**: an "Ask me before continuing" step's time limit is now saved as `expire_after_ms` and what happens when it runs out as `on_expire` (`stop`, or the button to answer with). Your agents are upgraded once when the app starts, and every saved version too; nothing changes in how they behave. Workflow files exported or deployed from the app now validate with the `graphrt` command as well. (#153)
- **Stricter workflow check**: the app now uses graphrt's workflow format v1, which refuses keys it does not know, so a typo in a step's settings is reported instead of being silently ignored. Tools can keep their own notes on a step under keys that start with `x-`. (#153)

### Fixed

- **Plugins that are slow to start no longer time out**: the first request to a plugin could fail with "timed out" on a slow computer, because the time the plugin needed to start was counted against the step's time limit. Starting now has its own limit (15 seconds) and the step's time limit begins when the plugin is ready. (#153)
- **Passages per answer now applies**: the chatbot always looked up 4 passages whatever you set on the knowledge base. It now uses your setting. (#122)
- **Linux without a password keyring**: on a computer whose keyring has no default keyring yet (a fresh install) or that runs no keyring at all, every bot reply and run failed with "credential store error: could not read the openai key", even when it only used Ollama. A key that was never saved now simply counts as not set, so Ollama and the AI tools on your computer keep working. Saving a key there now says what is wrong and how to fix it (create a default keyring in "Passwords and Keys", start a keyring, or unlock it) instead of a technical error. Keys are still never written to a plain file. (#144)

## [0.2.0] - 2026-11-26

Agents can now start on their own when something happens, the app speaks Bahasa Indonesia, and agents can use online services through MCP sign-in.

### Added

- **Start an agent when something happens**: plugins can offer events, and an agent can run on one. Pick it on the agent's Schedule screen under **Also run on an event**, for example "Meeting Notes: When a meeting is recorded" from the new Meeting Notes plugin. Picking an event activates the agent; the app watches for events in the background. (#117)
- **Bahasa Indonesia**: the whole app, the tray menu and notifications are in English or Bahasa Indonesia. It follows your system language at first and can be switched in Settings > General > Language or with the EN / ID toggle on the first Welcome screen. (#111)
- **Sign in to MCP servers with your account (OAuth)**: a server reached by web address can use "Sign in with my account" next to a token or no sign-in. Graphrt opens your browser, keeps the tokens in the system keychain, refreshes them on its own, and asks you to sign in again when needed. **Sign out** revokes them. (#96)
- **Plugins that add an online service**: installing a plugin such as Upwork adds its MCP server to Connections > MCP servers with safe approval rules (for Upwork, only tools that look things up run without asking, never one that sends). Removing the plugin signs out and removes the server. (#96)
- **Choose which MCP tools ask first**: every MCP server card lists its tools and lets you change, per tool, whether it asks before it runs. (#96)
- **Chatbot replies appear while they are written**: in Try it and in the chat view the bot's answer grows word by word instead of showing up only when it is finished. (#121)
- **Charts, tables, cards and KPI tiles in run results**: when an agent returns them (for example from the new UI Render plugin), the Run result screen shows them instead of plain text, with "Show as table" for charts. An "ask me first" step can be a card whose buttons and fields give the answer. (#130)

### Changed

- **Runs page redesign**: the full width table shows where each run ran, a clear status, who started it and how long it took. One toolbar filters by status (with counts), agent and place, a Today summary shows runs, done, failed and waiting, and empty pages say what to do next. (#123)
- **Home on a fresh install**: "What should your agent do?" is now the main box, with six templates under it and a Getting started stepper across the top. (#94)
- **Knowledge page**: one **Add knowledge** card for files, a folder or a website, followed by your knowledge bases and search. (#91)
- **Plugins page** loads more plugins as you scroll, and the sidebar has icons. (#93)

### Fixed

- The Connect step of the first-run setup no longer shows a stray amber dot before its warnings. (#92)
- Windows builds and tests pass again (line endings, Windows-only checks). (#119)
- On Linux, downloading Node.js for plugins no longer fails now and then with "Text file busy" when another program starts at the same moment. (#129)

## [0.1.8] - 2026-11-24

Put it online now deploys to Fly.io.

### Changed

- **Put it online is available**: the app pins the graphrt CLI 0.6.0 (with `deploy --direct`) and downloads it, checksum-verified, after you approve, the first time you put an agent online on Fly.io. (#89)

## [0.1.7] - 2026-11-24

Put it online (Beta), an easier first-run setup and drag and drop for every upload. Deploying needs the graphrt CLI that 0.1.8 pins; until then Review says "Online deploy is not available yet".

### Added

- **Put it online (Beta)**: "Where should it run?" on the agent's page offers This computer, Online (Fly.io) and, for IT teams, My own server. A checklist says in plain words what must change before an agent can go online, with one-click fixes. Review shows what will be created, the server location, the keys that will be copied and a cost note, then the progress in four plain steps. (#83)
- **Online agents in the builder**: the agent shows whether it runs on this computer or online and is working, paused or needs attention, with **Update with latest changes**, Pause / Resume, **Take offline** and History with **Go back to this**. **Make a new key** replaces the agent's API key. (#83, #84)
- **Runs on this computer and online**: Runs has All / On this computer / Online, with a badge on every row. (#83)
- **Connections > Online accounts**: connect Fly.io with an organization token. Google Cloud, AWS, Azure and Kubernetes credentials can be saved but do not deploy yet. Keys go to the system keychain and are never shown again. (#83, #84)
- **My own server** (for IT teams): **Download agent file (.grt)** with Docker instructions, or connect a running graphrt server. An optional server image can be set under Review > Advanced. (#83, #84)
- **Drag and drop for every upload**: on the Knowledge page, the sources of a knowledge base, **Install from folder or archive** on the Plugins page and every File input of the Test form. (#81)
- **File inputs can be tested**: the Test form takes files for File and Files inputs, picked or dropped. (#81)

### Changed

- **First-run setup is a step-by-step wizard** written for people who are not developers: how your agents should think (an AI account you already have, your company's API key, free private AI on this computer, or decide later), connect, keep running in the background, done. Technical details sit in closed disclosures. (#80)
- Dropping files anywhere else on the Knowledge windows no longer adds them; drop them on the drop zone. (#81)

### Fixed

- **Linux AppImage starts on Wayland**: it no longer aborts at startup in its bundled GTK; it uses XWayland unless you set `GDK_BACKEND` yourself. (#79)
- **Linux AppImage: programs Graphrt starts work on newer systems**: local AI tools, Node.js, plugins and MCP servers no longer inherit the AppImage's bundled libraries (for example Codex on Ubuntu 26.04). (#82)
- An AI tool on this computer that is found but does not start is shown as such, with the command to run to see why. (#82)
- The first-run choice to keep agents running from the system tray is saved. (#80)

## [0.1.6] - 2026-11-23

Trusted hosts for read-only lookups, so chatbots can look things up again without asking every time.

### Added

- **Trusted hosts for lookups**: each agent has a list of sites it may look things up on without asking, managed in Builder > Steps, the HTTP request inspector and the chatbot setup page. A request runs without asking only when it reads: GET or HEAD, no body, a host written out literally that matches a trusted entry, and keys only in the query or headers. Anything that changes data still asks, also on a trusted host. Only you add a host; the builder can only suggest one as a button. (#77)

### Changed

- A run refuses to start while it has a lookup on a host the agent does not trust, and says how to fix it. (#77)
- Runs with a trusted-host lookup follow no HTTP redirects, so a lookup's query never reaches a host nobody trusted. (#77)

### Fixed

- **Linux packages depend on `ca-certificates`**: without it the app exited at startup with "could not set up the download client" on a minimal install. (#76)

## [0.1.5] - 2026-11-22

A much smaller app that starts faster, and the first Linux builds.

### Added

- **Linux builds**: `.deb`, `.rpm` and AppImage packages for x86_64.

### Changed

- **The app no longer bundles Node.js**: plugins run on Node.js that Graphrt downloads, checksum-verified, from nodejs.org the first time a plugin needs it and only after you say so. The macOS app goes from about 114 MB to 16 MB, and updates are about 9 MB. (#73, #74)
- **Updating from 0.1.x**: installed plugins need the one-time download. A notice offers **Download now** or **Later**, and nothing downloads until you click. (#73)
- **Faster start**: a size-optimized build that keeps the engine at full speed, the Geist font ships with the app (no Google Fonts request, also offline), and common screens load in the background. (#74)

### Fixed

- The browser runtime's install progress shows its output lines again. (#73)

## [0.1.4] - 2026-11-22

More AI tools you can use on this computer, safer approvals and a lighter app.

### Added

- **More AI tools already signed in on this computer (Experimental)**: Gemini CLI, Cursor CLI, GitHub Copilot CLI, OpenCode and Qwen Code join Claude Code and Codex, with the same rules: off until you turn them on, never the default, no credential files read, and every call runs with no tools, no file writes and no shell. (#65)

### Changed

- **HTTP lookups that send inputs or keys now need an "Ask me before continuing" step.** (#69)
- **Lighter and faster**: the app is about 20 MB smaller, the first screen loads about 80% less JavaScript, the Nodes canvas lays out large graphs without freezing, idle background work is cut and the database writes less. (#67, #68)

### Security

- **"It asks before anything is sent" has no more side doors**: HTTP method tricks, GET requests carrying data, tool, plugin and agent steps, and approvals whose time limit answers with a sending button are all treated as sending. (#69)
- **Codex on this computer runs no commands**: its tools are switched off, and a call stops if Codex still tries to run one. (#66)
- **Keychain values are always masked** in events, stored runs and prompts. (#69)
- **Safer installs and downloads**: the Chromium installer gets a clean environment, MCP bearer tokens are sent only over HTTPS (or to localhost), plugin downloads reach public addresses only, and installing a plugin says that it runs code on this computer. (#69)
- **The plugin catalog must be signed** with a built-in minisign key; an unsigned or tampered catalog is not used, and a computer that saw catalog v2 never falls back to v1. (#64)
- **Approving a plugin never trusts more than you saw**: installs and trust are limited to the permissions shown, community plugin updates wait for you, a catalog entry and its archive must describe the same release, and catalog assets must come from the catalog's own releases. (#64)
- **Plugin archives and folders are handled safely**: archive headers cannot exhaust memory, sideloaded folders cannot be swapped while they are copied, one catalog entry is kept per plugin name, and names or publishers with invisible characters, or community entries claiming to be official, are dropped. (#64)
- Dependencies with advisories updated (React Router open redirect and XSS); `pnpm audit` is clean. (#69)

### Fixed

- Saved plugin details of two different plugins no longer share one file, and pruning them on macOS and Windows ignores case. (#64)

## [0.1.3] - 2026-11-22

Use the Claude Code or Codex account you already have, with no API key needed.

### Added

- **Use Claude Code or Codex already signed in on this computer (Experimental)**: Graphrt runs the official CLI you already use, in a throwaway folder with no tools, and never reads its credential files. Usage counts against your Claude or ChatGPT plan. Plain text, streaming and structured output work; "Run an agent" steps with tools and image input still need an API model. (#62)

### Changed

- **First launch asks "How should Graphrt think?"**: Claude Code or Codex on this computer, a local model with Ollama, an API key, or skip and explore first. No key is needed to start. Connections > AI models has cards for both CLIs. (#62)

## [0.1.2] - 2026-11-21

### Changed

- **Update popup in the corner**: the bottom-right popup now also appears when a new version is available (Update or Later) and while it downloads (progress, Hide), not only once it is ready. "Later" is remembered for that version. (#60)

## [0.1.1] - 2026-11-21

A visual builder for agents, approvals for tool calls and a new Plugins page.

### Added

- **Nodes view**: next to Steps, edit the workflow as a graph with ports, branches, error paths and loops. It has a step inspector for every step kind, an Add node palette with plugin actions (installed after your approval), live run states on the nodes, validation with a problems panel and "Fix with builder", canvas notes, a minimap and a Start inputs editor. Every save is a version with Undo and stays in sync with the builder chat. (#52, #53, #54, #55, #56, #57, #58, #59)
- **Stop the builder** while it drafts or changes an agent. (#57)
- **Agent tool approvals**: a "Run an agent" step whose tools ask first pauses on each tool call, with Allow and Decline in Test, Home, Runs and Review a run. (#50)
- **Approval time limits that expire**: an "Ask me before continuing" step with a time limit stops the run or answers with a chosen button when the time runs out. (#50)
- **Editable run limits** in Settings > Runner. (#50)
- **Plugins page**: plugins have their own sidebar item, a card catalog with tabs, search and categories, and a page per plugin with setup, the steps it adds, what it asks for and which agents use it. (#39, #40)
- **Plugin display names and icons** everywhere plugins are shown. (#41, #45)
- **Automatic plugin updates and an Updates notice on Home**: plugins update in the background only when the new version asks for nothing more; others wait for your approval. (#43)
- **Check for updates on the Plugins page**, with the slimmer catalog v2 and step details fetched on demand. (#49)
- **Community and Local plugins**: community plugins are labelled with their publisher, and Developer mode (Settings > About) installs a plugin from a folder or archive, labelled "Local · not reviewed". (#51)

### Changed

- **Home is a two-column dashboard**, and pages share one frame. (#42)
- **Connections is split into AI models, Secrets and MCP servers tabs.** (#48)

### Fixed

- **The full plugin catalog shows up again**: catalogs over 2 MiB were refused, so only the saved copy of 6 plugins showed. (#38)
- Plugins are only updated to newer versions, never downgraded. (#44)

## [0.1.0] - 2026-11-20

The first release of Graphrt Desktop, for Apple silicon Macs, signed with Developer ID and notarized. Agents are built and run on this computer with the Graphrt runtime.

### Added

- **Build an agent from a description**: your default model drafts a Graphrt workflow, Graphrt checks it and problems go back to the model to fix. The builder streams its work, rejects drafts that send without asking first or call placeholder addresses, and saves every chat change as a version. The builder chat is kept, and its model can be picked in the chat header. (#1, #8, #9, #19, #26)
- **AI models**: OpenAI, Anthropic, Gemini, DeepSeek and Ollama. The model picker lists every chat model your keys can use, and keys stay in the system keychain. (#1, #4, #6, #7)
- **Test runs and Runs**: a test form built from the agent's inputs, live steps with loop progress and plain errors, approvals before anything is sent, Stop, and a live view of the headless browser under a running browser step. Runs lists every run with its steps and raw log. (#1, #9, #20, #27, #33)
- **Schedules, chains and teams**: run agents on a schedule (a run missed while the computer slept runs once on wake or is skipped), start one agent when another finishes, and use agents as steps or as a team. (#1, #2, #5)
- **Knowledge bases**: add files, folders or websites; they are indexed on this computer, with local embeddings or OpenAI's, and agents search them. (#2)
- **Chatbots**: persona, tone, hand-off rules and knowledge, a Try it chat, and an Inbox where you take a chat over, reply and hand it back. (#2, #5)
- **Plugins** from the graphrt-plugins catalog: permissions shown before install, checksum-verified downloads, settings in the keychain, set up from the build chat. WhatsApp works through the WhatsApp Business API or your own WhatsApp linked by QR. (#3, #10, #22, #23)
- **MCP servers and secrets** in Connections. (#5, #29)
- **Home**: what needs you, agent cards with their next step, a Getting started checklist, this month's runs and tokens, and a box to describe a new agent. Agents can be renamed and deleted. (#5, #10, #11, #14, #25)
- **When something goes wrong**: failed runs, missing keys and plugins, and broken schedules, each with a button that fixes it. (#5)
- **Templates**, with "Find businesses on Maps and message them on WhatsApp" first; every template shows what it needs. (#34)
- **Menu bar or system tray icon, notifications and settings** for the runner, notifications, privacy and data. (#2, #5)
- **A short tour** of what Graphrt does, shown once. (#31)
- **Signed automatic updates** from GitHub Releases. (#36)
- **Local crash reports, no telemetry**: scrubbed reports stay on this computer until you choose to share one. (#35)
- **Windows and Linux support in the app** (wording, keychain, tray, keeping the computer awake). This release ships for Apple silicon Macs only; Linux builds start with 0.1.5. (#32)

[Unreleased]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.16...HEAD
[0.4.16]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.15...v0.4.16
[0.4.15]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.14...v0.4.15
[0.4.14]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.13...v0.4.14
[0.4.13]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.12...v0.4.13
[0.4.12]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.11...v0.4.12
[0.4.11]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.10...v0.4.11
[0.4.10]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.9...v0.4.10
[0.4.9]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.8...v0.4.9
[0.4.8]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.7...v0.4.8
[0.4.7]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.6...v0.4.7
[0.4.6]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.5...v0.4.6
[0.4.5]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.4...v0.4.0
[0.3.4]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.8...v0.2.0
[0.1.8]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Graphrt/graphrt-builder-desktop/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Graphrt/graphrt-builder-desktop/releases/tag/v0.1.0
