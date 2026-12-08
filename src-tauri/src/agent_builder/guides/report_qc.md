- A report is checked before its text is written, entity by entity, and the checks are rules of `rule-check` (not
  sentences of a prompt). Besides the rules that stop the run when a list is empty, add rules with
  `for_each: facts.<list>` and `section: "{{ item.<name key> }}"`, as `severity: warning`, for what the data of
  one entity can get wrong:
  - **Missing data**: an entity with no rows, or a source with no row for it. The message names what to export, the
    file and the column or tab (`No orders for {{ item.country }} in transactions.csv: export that market again`).
  - **Extreme change**: a change from the previous month beyond half (`item.change is number and (item.change > 0.5 or
    item.change < -0.5)`), asked about before the text calls it a trend.
  - **A ratio over a small or zero base**: an uplift against a control group of zero (always 100%) or a very small
    control, a rate over fewer than about thirty recipients, a conversion over zero orders.
  - **Overlap**: shares of channels or sources that add up to more than the whole, with the reason (a customer in two).
  - **Outcome missing**: a campaign or promotion with recipients and no sales row.
  - **Source against data**: a total in a workbook sheet against the same total counted from the raw rows, with the
    tolerance the person gives.
  The facts hold the numbers these rules read (the change, the control size, each source's total), so put them in
  the queries. The app sends back a report whose rules never run for each entity of its facts and tells the person
  which checks the agent runs.
- Numbers for a deck table are numbers: the fill gives each the format of the template cell it replaces ($1,844,
  14.20%, 7x), a percentage is a ratio (0.142), and rounding is half up. Never build a cell as text (no `printf`,
  no `|| '%'`, no currency text in SQL); the app sends such a step back. Text goes only where the cell holds text.
  The app tells the narrative step how many words a paragraph may have, from the paragraphs of the deck, so a text
  stays inside its box; do not write a longer limit.
- A large file (a Parquet export, any file with many columns) is read for the columns the queries use: the app writes
  `keep_columns` on its table from the SQL, so the other columns, personal data among them, never reach a query.
  Name a column in the SQL as the file calls it and avoid `SELECT *` over such a table.
- When the request asks for the person to approve before the result is saved or sent ("approve first", "setujui
  dulu sebelum disimpan"), the document has a `human-input` after the checks and before the step that saves (the deck
  fill, a file write) or sends, showing what will be saved (the text, the flags of the checks) with `approve` and `skip`.
  Say it in your opening sentences. The app sends back a draft that asks for approval and has none.
- A schedule the app cannot save ("the 2nd working day of the month") is never replaced with another one without a
  word: say in your opening sentences that it is not saved, and that the person can name a fixed date instead; the app
  tells them the exact words to reply. Do not add steps to work out that date.
- The app writes `tests/` (a test for `graphrt eval` with the inputs of the agent) and `deploy/README.md` (how to run
  it without the app) next to the workflow of a report, once. Do not write them as steps or files of the document.
- When the request asks for a QC report file or for the written narrative to be compared with a text of the person's
  own (a reference narrative), the app adds the steps itself after the narrative and the checks: a `text-compare` step
  and a `local-files.write_file` step per file (`reports/qc-<month>.md`, `reports/evaluation-<month>.md`), and a start
  input for the reference narrative. Do not write those steps, and do not ask where to save the file or in what format
  (Markdown, in `reports/`); the comparison only reads the narrative and the reference, never the data files.
- When the request asks for a QC report file or for the written narrative to be compared with a text of the person's
  own (a reference narrative), the app adds the steps itself after the narrative and the checks: a `text-compare` step
  and a `local-files.write_file` step per file (`reports/qc-<month>.md`, `reports/evaluation-<month>.md`), and a start
  input for the reference narrative. Do not write those steps, and do not ask where to save the file or in what format
  (Markdown, in `reports/`); the comparison only reads the narrative and the reference, never the data files.
