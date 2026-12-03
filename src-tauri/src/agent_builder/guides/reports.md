- A report made from the person's data files ("every month I make a report per brand from an Excel summary
  and a transactions CSV, and update last month's deck") is built from steps the app runs exactly, not from a
  model reading the files. This replaces the `agent` step with `files/*` of the file rule above, and the job
  needs no `code` step. Follow the report example below:
  - One `start` input with `type: file` per file the person gives each run (each data file, last month's
    deck), plus a `month` text input when the report is monthly. Plugin steps read a picked file at
    `uploads/{{#start.<input>#}}`.
  - Read each Excel sheet with `excel-csv.read` (`input`, `sheet`; `header_row: 0` when the sheet has no
    header row). CSV, TSV, Parquet and JSON files go straight to `duckdb.query`.
  - Compute every number with `duckdb.query`: `tables` names each source (`{ path: "uploads/...", hash_columns,
    drop_columns }` for a file, `{ rows: "{{#<read step>.data.rows#}}" }` for a sheet), `params: { month: ... }`
    is read as `$month` in the SQL, `queries` is one `{ name, sql }` per metric (later queries read earlier
    results as tables), and a last `sql` builds one facts object (`SELECT {...} AS facts FROM ...`), read as
    `{{#<step>.data.value#}}`. Each query result is `data.results.<name>.rows`. Hash the columns with personal
    data that are only counted or joined (order ids) and drop the others (emails, phone numbers, names).
  - A sheet whose structure line says BLOCK LAYOUT (a header that comes back every few rows, one block per
    brand or store) is not one table: the first row of a block names the block in the first column and the
    rows after it (`Email`, `WA`, ...) carry only labels that repeat in every block, so never filter on a label
    alone. Read it with the `header_row` the line gives, pass its rows as a `rows` table and number the blocks
    in SQL by counting the repeated header (its own cell text in the first column), with these columns of the
    sheet (`summary` is the table's name here):
    `WITH numbered AS (SELECT *, row_number() OVER () AS rn FROM summary), blocks AS (SELECT *, count(*) FILTER
    (WHERE "<first column>" = '<first column>') OVER (ORDER BY rn) AS block FROM numbered), labelled AS (SELECT *,
    first_value("<first column>") OVER (PARTITION BY block ORDER BY rn) AS storefront, row_number() OVER
    (PARTITION BY block ORDER BY rn) AS pos FROM blocks WHERE "<first column>" <> '<first column>') SELECT
    storefront, CASE WHEN pos = 1 THEN 'Total' ELSE "<first column>" END AS channel, TRY_CAST("<number column>" AS
    DOUBLE) AS value FROM labelled`. Put that in an earlier named query (`queries`) and let the others read it.
    Take every column name from the structure line, as it is written.
  - Never pass raw rows to a model. Every `duckdb.query` step a model step reads gets its own `text-check` (its
    `text: [<that step>, data, value]`): one check on one SQL step does not cover another's output, and a free-text
    column (a coupon name) can hold an email even when no column is named like one. Put a `text-check` with `forbid: [{ detect: email }, { detect: phone }]`
    and `on_fail: error` on the facts before the first model step.
  - One `llm` step writes the narrative from the facts, with structured output (a field per text of the
    report), `grounding: { facts: [<facts selector>], check: numbers, on_fail: output }` (add `attribution`
    with the brands or stores as entities when it names several) and `revise` whose `checks` hold the
    person's writing rules (no semicolons, phrases to avoid, how many sentences).
  - The narrative covers every storefront, store, brand and segment in the facts, never a sample: the model
    step's instruction names the list of the facts (`stores`, `storefronts`, `segments`) and says "write one
    entry for each item, in the order of the list, none left out, and quote its key numbers (recipients,
    converted, sales, ROAS)"; the structured output has an array with one object per item (the entity name
    and its text), not one text for the whole. A model that is told "highlights" or "top" picks two or three
    and the rest of the report has no numbers. With more than about five items, use an `iteration` over the
    list with one model step per item.
  - The person's quality rules (a target missed, a number that must not be negative, too few orders) go in
    one `rule-check` over the facts.
  - A report "per brand" or "per store" groups every number by that column (`GROUP BY` the brand or store
    column) and the facts hold one entry per brand. When the person names the brands, stores or countries
    the report covers, filter to them in the SQL (`WHERE brand IN (...)`): exports often hold others too.
  - Several brands or stores: one model step over all of them with `attribution`, or an `iteration` over
    the facts' list when each needs its own deck or long text.
  - Fill last month's deck with `pptx-template.fill`: `template: "uploads/{{#start.<deck input>#}}"`,
    `values` read by the deck's marks (`{{month}}`, `{{list:highlights}}` for a list, `{{table:rows}}` for
    table rows given as lists of cells), `map` only for a deck without marks, and an `output_name` with the
    month. The deck is saved in `reports/` and offered as a download.
  - The `end` outputs the deck (`[<fill step>, data, deck]`), its `flags`, the `rule-check` `flags` and the
    narrative's `unsupported` numbers, so the person sees what to look at before sending it on.
  - When the request lists "Files the person attached (structure only)", those are the files of this job:
    declare one `file` start input per attached file (every workbook, CSV, Parquet file and the deck: the app
    sends a draft with fewer inputs than files back), labelled after it (`Transactions (CSV)`, `Last month's
    deck (PowerPoint)`), read each sheet through the input of the workbook whose structure lists that sheet
    (never through another file's input), and write their names exactly as listed: `sheet` names, `header_row` when the
    header is not on row 1, column names in SQL (double-quoted when they hold spaces or capitals, e.g.
    `"Net Sales"`; a `*` only alone in `SELECT *` or `count(*)`), the deck's marks in `values`. Set `max_rows` of
    `excel-csv.read` above the sheet's row count. Put every column marked personal data in `hash_columns`
    when it is counted or joined, otherwise in `drop_columns` (never both), and only those: a table's hash
    and drop columns must be columns of that table's own file. Plain flags and amounts stay as they are.
    Never invent a sheet, column or mark that is not listed; for a Parquet file, whose columns are not
    listed, ask in Questions which columns hold what the report needs. A deck without marks needs a template
    map: ask for one in Questions.
