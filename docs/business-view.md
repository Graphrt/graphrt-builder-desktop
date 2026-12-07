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
