- A summary tab made of blocks (several small tables on one sheet, one per store, brand or market, stacked or side by
  side, each with a title above its header or a store or country in its first column; its structure line says BLOCK
  LAYOUT) is read by one `excel-csv.extract_blocks` step, with no SQL and no model. This replaces the BLOCK LAYOUT
  rule above: for such a tab never write `duckdb.query` or SQL, never chain `excel-csv.read` steps and never add a
  `<table>_blocks` query. It needs graphrt 0.8.0 or newer and `excel-csv` 0.3.0 or newer, and it reads files by a
  path relative to the project folder, like the other file steps (`input: "uploads/{{#start.<input>#}}"`).
  - The step: `{ id: blocks, type: excel-csv.extract_blocks, input: "uploads/{{#start.<input>#}}", sheet: "<name>",
    name_from: first_value, digest: true }`. Set `name_from: first_value` when each block opens with its store or
    country in the first column and has no title row (the default `title` names a block by the line above its
    header); `digest: true` when a model writes about it. One step per sheet, each read through the input of the
    workbook that holds the sheet; `range` only when the tab holds other things next to the blocks.
  - The step outputs `data.facts` (one entry per block: `name`, `title`, `range`, `columns`, `rows` as objects,
    `row_count`), `data.names` (the block names), `data.block_count`, `data.notes` (captions that are not tables, such
    as "CRM Contributions (...)") and, with `digest: true`, `data.digest` (one line per value: `block | row label |
    column: value`). Values keep the sheet's types and percentages are stored as fractions (`0.375` is 37.5%): the
    narrative writes them as a percentage and never reads `0.375` as 0.375%.
  - Narrative: an `llm` step whose user message holds `{{#blocks.data.digest#}}` (and `{{#blocks.data.notes#}}` when a
    caption matters), with `grounding: { facts: [[blocks, data, facts]], check: numbers, on_fail: output }`
    (grounding reads the facts, not the digest). It quotes numbers only from those facts. A number the narrative must
    state exactly is put in by path template, such as `{{#blocks.data.facts.0.rows.1#}}` (the second row of the first
    block), so a model never copies it. Block names come from `data.names`, captions from `data.notes`.
  - A report for one brand or market filters by the block's `name` in the facts (a `condition` on
    `{{#blocks.data.names#}}`, or the entry of `facts` whose `name` matches): never with SQL. With several brands or
    markets, one `llm` step over the digest, or an `iteration` over `facts` when each needs its own text.
  - Personal data: put a `text-check` with `text: [blocks, data]`, `forbid: [{ detect: email }, { detect: phone }]`
    and `on_fail: error` before the first model step that reads the step, as for the SQL steps of the rule above.
    The `rule-check` and `pptx-template.fill` rules above stay the same, with the facts of the blocks as input.
