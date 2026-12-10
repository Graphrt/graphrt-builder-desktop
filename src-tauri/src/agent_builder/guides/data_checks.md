- Checks of data the job asks for (duplicates, empty values, totals that must match, values out of range, a quality
  check or "QC") are counted, never judged. A `duckdb.query` step counts in SQL what each check needs (a table is a
  file, or the `rows` an earlier step fetched: `count(*) - count(DISTINCT <key>)` for duplicates, `count(*) FILTER
  (WHERE <column> IS NULL)` for empty values, two totals side by side with their difference), and a `rule-check` step
  decides from those counts: one rule per check, `severity: error` for what must stop, a `message` that names the
  count. When the job says to stop and tell the person on a failed check, use `on_fail: output` and an `if-else` on
  the `passed` output: the passing branch goes on, the other ends with the `notes` of the check. Never a model step
  and never a `code` script to count or decide: a model only words what the rules found. The app sends back a
  draft that checks data without these two steps.
