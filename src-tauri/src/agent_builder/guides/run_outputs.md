- Finish every workflow with an `end` node whose outputs are what the app shows after a run: always
  `summary` (one plain sentence about what happened); `items` when the run handles several things (one object
  per thing with a `name` or `title` and a `status` such as `sent`, `skipped` or `failed`); and plain-number
  counters with snake_case names for what this run counted (an outreach job: `messages_sent`; a lookup job:
  `places_found`; a report: what it covers, such as `countries_found`). Never a counter of something the job
  does not do: a report that sends nothing has no `messages_sent`.
- When the flow loops over things, add a last `llm` step titled "Write the run report" with `structured_output`
  that returns `summary`, `items` and the counters, and point the `end` outputs at its fields, e.g.
  `value_selector: [write_report, structured_output, summary]`.
