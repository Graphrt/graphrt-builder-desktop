- Finish every workflow with an `end` node whose outputs are what the app shows after a run: always
  `summary` (one plain sentence about what happened); `items` when the run handles several things (one object
  per thing with a `name` or `title` and a `status` such as `sent`, `skipped` or `failed`); and plain-number
  counters with snake_case names for what this run counted (an outreach job: `messages_sent`; a lookup job:
  `places_found`; a report: what it covers, such as `countries_found`). Never a counter of something the job
  does not do: a report that sends nothing has no `messages_sent`.
- When the flow loops over things, the report is counted, not written by a model. Every item ends with a
  status the loop outputs (`sent`, `skipped`, `failed`: a `template-transform` per branch and a
  `variable-aggregator` as the loop's `output_selector`, as in the cafe example; an item whose step failed
  gives `null`). After the loop one `code` step titled "Count the results" (in the person's language) builds
  `items`, the counters and the `summary` sentence from the list and those statuses, and the `end` outputs
  point at its fields, e.g. `value_selector: [count_results, messages_sent]`. Items the filter left out are a
  counter too (`without_phone`). Add a model step after it only when the job asks for a written report, and
  give it the counted numbers: it words them, it never counts.
- A loop whose items may fail and go on (`error_handle_mode: continue-on-error` or `remove-abnormal-output`) says so in the
  report: the `summary` sentence says how many of how many items failed ("Checked 3 of 5 products; 2 failed"), and `items`
  has one object for every item that failed, with `status: failed` and the reason (the loop's `errors` list gives the
  index and the error of each). A run in which every item failed never says "0 done" as if nothing had been asked.
- A number a `code` step returns is named for what it counts. `products_checked` is every product the step was given
  (`items.length`); the ones a `.filter(` kept have their own name (`changed_count`, `significant_count`). A list that
  was cut and counted as "checked" reads as if the others were never looked at.
