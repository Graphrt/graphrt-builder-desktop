# Record a browser task

New agent > **Record a browser task** turns something you do once in a browser window into an
agent. It is the Desktop side of the `browser-automation` plugin's recorder (spec section 5 of
`docs/specs/browser-automation.md` in graphrt-plugins). The card shows only in the desktop app and
only when the plugin is installed.

## Getting the plugin (one click)

The card is shown in the desktop app whether or not the plugin is installed (without it the card says "Install and record").
The wizard then has one button per missing piece, and goes on to step 1 as soon as nothing is missing:

1. **Install and turn on.** Shows the catalog's own words first: the *Experimental* label, the plugin's terms-of-service warning
   (`tos_notes`), what it asks for and "about 150 MB, once". The plugin is `experimental`, so the marketplace offers it on its **beta**
   channel only; the app already reads that listing for plugins with no stable version, so there is no switch to flip. One click
   installs it from the catalog (with the plugin runtime, Node, when that is missing too), runs
   `node node_modules/playwright/cli.js install chromium` in the installed plugin's folder (`install_plugin_browser`, with `HOME` set and no
   custom `PLAYWRIGHT_BROWSERS_PATH`), then trusts it with exactly the permissions that were on screen.
   The same download follows **Install** on the plugin's own page for every plugin whose catalog entry says `needs_browser`.
2. **Progress and failure.** The download's lines come from `node-runtime-event` ("Downloading the browser · 40%"). If it fails (offline,
   disk full) the plugin **stays installed**; the page says why (`it is installed, but its browser (Chromium) could not be downloaded: ...`),
   the wizard shows **Download the browser** to try again, and until then the plugin itself answers `setup_required`.
   The wizard asks `plugin_browser_status` (the Chromium build that plugin's own Playwright expects) before it opens a window, so a missing
   browser is explained here, not as an error of the window.
3. **Turn it on** for an installed plugin that is not trusted yet; **Download the browser** for a trusted one that has none.

Checking it with the real release: `cargo test --lib a_real_catalog_plugin_downloads_its_own_chromium -- --ignored` (its comment gives the
private `HOME` and the tarball variable; it downloads about 150 MB).

## What you do

1. **Where.** Name the agent, give the page to start on, confirm the sites the recording may use (filled from the
   page's own site, one per line, `*.example.com` for every subdomain) and say whether the site needs a login:
   none, a saved login, or "log in now and save it" (a window opens; you log in and close it).
2. **Do the task.** A browser window opens on your screen. The app lists each step as it is seen. **Pause** leaves what you do
   out of the agent, **Mark as sensitive** drops a typed value, **Finish recording** ends it. Closing the window or
   reaching a limit (30 minutes, 500 steps) ends it too.
3. **Check and save.** Remove steps, choose "Ask every time" for a value you do not want kept, name the agent, and decide
   whether the plugin may act on the sites from now on. The agent is saved like any other and opens in **Try it**.

## How it works

- The recording lives in the memory of the plugin process, and the sites it may act on are the ones you confirmed for it, so the
  recorder runs the plugin on a **process of its own** (`plugins::isolated`) with `BROWSER_AUTOMATION_ALLOWED_DOMAINS` set for this
  recording. The settings stored in the keychain are not changed. The process, and with it the window, ends when you finish or
  discard the recording, or when the app closes.
- A plugin process starts without a screen (graphrt passes only `PATH`, `HOME`, ...), so this process also gets the app's
  `DISPLAY`, `WAYLAND_DISPLAY`, `XAUTHORITY`, `XDG_RUNTIME_DIR` and `XDG_SESSION_TYPE`. No other plugin gets them.
- **Pause is the plugin's** (`record_pause`, `record_resume`, plugin `0.1.0-experimental.4` or newer; `browser_recorder::version` keeps the rule
  and an older plugin is asked to update before a window opens). While paused nothing becomes a step, a warning or a value the plugin
  reads; `record_status` says `state: "paused"` and the live list follows it. The field being typed in is taken at the pause, and one
  still focused is dropped at the resume. Resuming on another page than the one paused on adds a `close` + `open` step and the warning
  "The recording was resumed on a different page...", which the app shows in the person's language. The app keeps no step-range
  bookkeeping any more.
- "Mark as sensitive" is still the app's: the plugin takes `sensitive_steps` only when it stops, so the app notes the marked step
  numbers and gives them to `record_stop` (a live `record_mark_sensitive` op was not built).
- The check screen edits the YAML the plugin returned (`browser_recorder/workflow.rs`): drop steps (the nodes around them are
  joined again), make an input a secret, rename. A workflow that is not one straight line is refused rather than rewired.
- Nothing typed in a password, code or card field is ever read by the plugin; a value marked as sensitive is also hidden from the
  live list. No step text is written to the app's log.

## Watching a test run

On the Test screen of an agent whose workflow has a `browser-automation.open` step, "Watch it in a browser window" is on by default
(desktop app only, plugin `0.1.0-experimental.4` or newer; an older plugin gets a note to update). The run is started with
`start_run(..., watch: true)`:

- the run uses **a copy of the workflow** (`browser_recorder::watch::watch_copy`) with `headed: true` and `highlight: true` on every
  `open` step; the saved agent, its versions and its normal runs are not changed (hidden, headless);
- the plugin process of that run gets the app's display variables (`RunPluginEnv::windows`, the same ones the recorder's process gets),
  because graphrt starts a plugin without `DISPLAY`. Other plugins and other runs do not get them;
- `highlight` frames the element for a fixed 400 ms and is drawn by Playwright as an overlay element, so a page script could notice it:
  it is for tests a person watches, never for real runs;
- without a screen the plugin answers `setup_required` and the test stops with that message;
- Run again on a finished watched test is watched again.

The plugin must **not** run under `--plugin-sandbox enforce` for the recorder, `login` or watched runs (the window cannot reach the
screen once a sandbox is declared). The app does not start plugins that way.

## Not here yet

- Redoing one failed step by recording again from that point.
- A live "mark as sensitive" in the plugin (the app uses `sensitive_steps` when the recording stops).

## Checking it by hand

`cargo test --lib browser_recorder_real` runs against a checkout of the plugin when `BROWSER_AUTOMATION_PLUGIN_DIR` is set (the
recorded workflow of the plugin's own test compiles with the real node descriptors and saves). The ignored test
`a_real_window_is_recorded_and_saved` drives a real Chromium window on a virtual display; its comment says what it needs.

The ignored test `a_real_watched_run_shows_a_window_and_a_normal_run_does_not` runs a saved agent watched and normal against the real
plugin and a fixture page on 127.0.0.1 (`xvfb-run -a cargo test --lib a_real_watched_run -- --ignored`, with
`BROWSER_AUTOMATION_PLUGIN_DIR` pointing at a plugin checkout that had `npm ci`); the plugin's action log shows `headed` and `highlight` on
the watched run only.
