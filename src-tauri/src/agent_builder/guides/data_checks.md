- Checks of data the job asks for (duplicates, empty values, totals that must match, values out of range, a quality
  check or "QC") are counted, never judged. A `duckdb.query` step counts in SQL what each check needs. Its tables are
  files or the rows an earlier step fetched (`tables: { crm: { rows: "{{#fetch_crm.data.rows#}}" } }`), and its last
  `sql` returns one row with one value, the counts: `SELECT {'duplicates': count(*) - count(DISTINCT id),
  'empty_email': count(*) FILTER (WHERE email IS NULL), 'total_gap': (SELECT sum(amount) FROM crm) - (SELECT
  sum(amount) FROM warehouse)} AS checks FROM crm`. A `rule-check` step decides from those counts: `values: { checks:
  [<counting step>, data, value] }`, one rule per check (`when: checks.duplicates > 0`), `severity: error` for what
  must stop, a `message` that names the count. A `duckdb.query` has the outputs `data` and `next_cursor` only (no
  `rows`). When the job says to stop and tell the person on a failed check, use `on_fail: output` and an `if-else` on
  the `passed` output: the passing branch goes on, the other ends with the `notes` of the check. Never a model step and
  never a `code` script to count or decide: a model only words what the rules found. The app sends back a draft that
  checks data without these two steps.
