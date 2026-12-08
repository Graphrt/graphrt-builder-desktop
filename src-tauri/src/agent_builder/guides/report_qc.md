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
