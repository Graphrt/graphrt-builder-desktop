# Home as the control center for business people

Decision: no new page. Home already holds what a business person opens the app for (what needs
me, my agents, recent runs, this month). We make that one screen answer four questions in this
order, and fold the pages that repeat it into it over the next stages.

1. **Monitor**: "Last 7 days" tiles, then "Needs you" (approvals, waiting chats, failed runs,
   agents not ready), then agent cards with their last result.
2. **Collaborate** (Studio only, hidden on Desktop): who works on what and who approved. Needs
   data the server does not keep yet (who started a run, who answered an approval, comments).
3. **Run**: "Run now" on every card, schedule on the card, describe-a-job box on the side.
4. **Manage**: agent menu on the card, one "Abilities" area instead of Plugins, Skills,
   Knowledge and Connections as four items.

## What the research said (short)

- Zapier Agents, Relevance AI and Relay keep one list of runs that wait for a human. Relevance
  has Approvals, Escalated, Errors tabs with bulk approve. Graphrt has this data in four places.
- Only n8n shows "time saved", and it is an estimate the builder fills in. Nobody shows measured
  money saved. So ours is a labelled estimate the user sets, never a claim.
- Linear, Slack and Stripe: one personal queue, a few numbers above it, plain words, details one
  click deeper. A digest belongs in the same place, opt in, and is skipped when nothing changed.
- Time to first result matters more than setup done: templates and a described job, as Lindy,
  Gumloop and Airtable do. Graphrt already has both.
- Ethics: no fake notifications, no punishing streaks, export always easy.

## Stages

1. (this change) "Last 7 days" tiles on Home, from runs already loaded, same on Desktop and Studio.
2. One "Needs you" queue: approvals across agents with a sidebar badge, merge Inbox and Review.
3. Studio team layer: activity feed and "who", after the server stores them (graphrt-studio).
4. One "Abilities" area, and an opt-in daily summary inside the app.

## Team layer for Studio: the data contract

The UI is built (Home "Team activity", comments in the run review) and shows nothing until the
Studio server answers these commands. Same transport as every other command: `POST /rpc/{command}`
with JSON arguments, the session cookie and `X-CSRF-Token`. A server that does not know a command
may answer `not_found` ("unexpected command ...") or HTTP 404/501: the UI then hides the section,
it is not an error. The desktop app never calls them (no team on one computer).

Shapes are in `src/api/teamActivityTypes.ts`; the UI drops entries it cannot read.

| Command | Arguments | Answer | Who may call |
| --- | --- | --- | --- |
| `list_team_activity` | `{ limit: number }` (1 to 50) | `{ events: Event[] }`, newest first | viewer, operator, owner |
| `list_comments` | `{ target: { kind: "run" \| "agent", id } }` | `{ comments: Comment[] }`, oldest first | viewer, operator, owner |
| `add_comment` | `{ target, text }` (1 to 2000 chars) | `null` | operator, owner (viewer: `forbidden`) |
| `delete_comment` | `{ commentId }` | `null` | the author, or an owner |

`Event` = `{ id, at (RFC 3339), kind, actor: { id, name } | null, agentId | null, agentName | null, runId | null }`.
`kind` is one of `run_started`, `run_succeeded`, `run_failed`, `approval_answered`, `agent_shared`,
`agent_edited`, `comment_added`, `member_joined`. `actor` is null for a schedule or the system.
`Comment` = `{ id, author: { id, name }, text, createdAt, isMine }`; `isMine` is computed for the caller.

### What an approval answer says: `outcome`

`approval_answered` can say "approved" or "declined" only when it knows what the pressed button meant.
For a tool call (Allow / Decline) the answer already is `{"approvals": {<call id>: bool}}`. For the
buttons of an approval step (`human-input`) the workflow itself declares it, and Desktop copies it into the
answer it sends to `resume_run`:

```yaml
# in the workflow, on the step's buttons (optional; graphrt ignores the key)
actions:
  - { id: send, title: Send, outcome: approve }
  - { id: hold, title: Hold, outcome: reject }
  - { id: later, title: Ask me later }      # no outcome: a choice, not a yes or a no
```

```jsonc
// POST /rpc/resume_run  (the person pressed Send)
{ "runId": "...", "nodeInputs": { "<resume key>": { "action": "send", "values": {}, "outcome": "approve" } } }
```

- The builder writes it on the buttons of an approval question that mean yes or no, and leaves it off a choice (its guide says so,
  `src-tauri/src/flow/format_guide.md`). A word other than `approve` or `reject` is refused when a workflow is checked.
- `outcome` is `"approve"` or `"reject"` and sits next to `action` and `values` in the answer of a
  `human-input` step. It is **absent** when the step does not declare one for that button (a free choice, a
  form, a workflow written before this): the server then keeps `decision: "unknown"` as it does today. Any
  other word is never sent.
- It comes only from what the step's definition says (`outcome:` on the action). Desktop never guesses it
  from a button's id or title (`approve`, `reject`, "Yes"...): a button called `approve` without the key has
  no outcome.
- Older servers ignore the extra key, and Desktop without Studio does nothing with it. graphrt ignores it too:
  the step's branch is still chosen by `action`.
- Desktop also writes it into the pause data it shows (`data.actions[].outcome`, in `get_run_review` and the
  run's `pauseReasons`), so a reader of those sees the same meaning.
- What a server needs to read it: in the `resume_run` handler, for each answer in `nodeInputs` that has an
  `action`, read `outcome`; one `approve` gives `decision: "approved"`, one `reject` gives `"declined"`,
  several answers in one call with both gives `"mixed"`, none given keeps `"unknown"`.

Server side, what must be stored (nothing of this exists today, found in the audit):
- who started a run (`runs.started_by`) and who answered each approval (`answered_by`), so the
  events above can name a person; a scheduled run has no actor;
- comments (target, author, text, time), deleted for real when deleted;
- every event is visible to every member of the team, never to another team (multi tenant).

Permissions by role:

| | viewer | operator | owner |
| --- | --- | --- | --- |
| read activity and comments | yes | yes | yes |
| write a comment | no | yes | yes |
| delete a comment | no | own | any |
| Admin (members, audit) | no | no | yes (already built) |

Not in this contract on purpose: notifications to people (separate, opt in) and any per-person
usage ranking.

## Problem and error texts, and what graphrt could add

Checked in the real Desktop in Indonesian: problem titles, buttons and run errors are already
translated, by the Rust `ProblemTexts` and by `src/lib/errorHelp.ts`, which maps the stable error
kind (`error_type`) to a sentence. The English texts seen in the preview ("Gmail sign-in expired",
"WhatsApp was logged out", "OpenAI ran out of credit") are sample data of `pnpm dev`; the desktop
never makes connection reminders yet. Text that graphrt or a plugin writes itself is quoted as it is.

graphrt now sends two exact kinds (graphrt#307, in the pinned revision): `model_quota` (the AI account
behind the key has no credit left) and `session_logged_out` (a plugin's linked session ended, for
example WhatsApp Web). `errorHelp.ts` explains both in every language (the guessed `insufficient_quota`
and `quota_exceeded` are gone), and a failed run with either kind gets the matching problem card
(`ProblemTexts`: "model did not answer, check key and credit" and "account was signed out").
