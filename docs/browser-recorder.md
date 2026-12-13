# Record a browser task

New agent > **Record a browser task** turns something you do once in a browser window into an
agent. It is the Desktop side of the `browser-automation` plugin's recorder (spec section 5 of
`docs/specs/browser-automation.md` in graphrt-plugins). The card shows only in the desktop app and
only when the plugin is installed.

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
- The plugin has no pause and takes "sensitive" only when it stops. The app notes the step numbers recorded while paused and the ones
  marked, gives the marked ones to `record_stop` (`sensitive_steps`) and starts the check screen with the paused ones removed.
  Pausing therefore leaves steps out of the agent, but the plugin still sees them (never a sensitive field's value) until then.
- The check screen edits the YAML the plugin returned (`browser_recorder/workflow.rs`): drop steps (the nodes around them are
  joined again), make an input a secret, rename. A workflow that is not one straight line is refused rather than rewired.
- Nothing typed in a password, code or card field is ever read by the plugin; a value marked as sensitive is also hidden from the
  live list. No step text is written to the app's log.

## Not here yet

- "Try it" runs the saved agent like any agent, headless. Showing each step on a visible window (`highlight`) and a pause that
  the plugin itself honours need a change in the plugin.
- Redoing one failed step by recording again from that point.

## Checking it by hand

`cargo test --lib browser_recorder_real` runs against a checkout of the plugin when `BROWSER_AUTOMATION_PLUGIN_DIR` is set (the
recorded workflow of the plugin's own test compiles with the real node descriptors and saves). The ignored test
`a_real_window_is_recorded_and_saved` drives a real Chromium window on a virtual display; its comment says what it needs.
