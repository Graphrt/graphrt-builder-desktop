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
    A block name is the sheet's own label (`AuroraRun.id`: brand and country code in one cell): tell the step to title
    each entry with a readable name (the brand and the country in words) and never to count blocks as countries or
    segments; a count is stated only when the facts hold it.
  - A report for one brand or market filters by the block's `name` in the facts (a `condition` on
    `{{#blocks.data.names#}}`, or the entry of `facts` whose `name` matches): never with SQL. With several brands or
    markets, one `llm` step over the digest, or an `iteration` over `facts` when each needs its own text.
  - Personal data: put a `text-check` with `text: [blocks, data]`, `forbid: [{ detect: email }, { detect: phone }]`
    and `on_fail: error` before the first model step that reads the step, as for the SQL steps of the rule above.
    The `rule-check` and `pptx-template.fill` rules above stay the same, with the facts of the blocks as input.
  - Every sheet whose structure line says BLOCK LAYOUT (stacked blocks, or tables side by side) gets its own
    `excel-csv.extract_blocks` step, whatever its name (a CRM summary, New Vs Existing, Uplift per storefront): the
    app sends a draft back that reads one with `excel-csv.read`, and SQL is only for flat tables (a CSV, a sheet with one
    header row). The narrative reads the digest of each block sheet and the facts of the SQL step together: list
    every facts source in `grounding.facts`, e.g. `[[blocks, data, facts], [numbers, data, value]]`. A block step
    that no model step reads is sent back too: the deck's numbers come from the blocks. A table of a deck that must
    hold a block's cells comes from a second step with `row_format: arrays`, whose `data.facts.0.rows` are lists of cells.
  - The narrative covers the whole tab: its message holds `{{#blocks.data.names#}}` and its instruction says "write one
    entry for each name, in order, none left out, with its key numbers"; a draft whose model step reads the blocks
    without listing their names is sent back. When the person asks for a report "per brand" and the tab has one block
    per store or market, the blocks are what the report is about: the SQL facts (a transactions CSV) add to them, they
    do not replace them.
  - Example (a summary tab of stores, a CSV for the rest):
```yaml
- { id: crm, type: excel-csv.extract_blocks, title: "Read the CRM summary tab", input: "uploads/{{#start.detail#}}", sheet: "summary", name_from: first_value, digest: true }
- { id: uplift, type: excel-csv.extract_blocks, title: "Read the Uplift tab", input: "uploads/{{#start.detail#}}", sheet: "Uplift", digest: true }
- { id: tab_check, type: text-check, text: [crm, data], forbid: [{ detect: email }, { detect: phone }], on_fail: error }
- { id: uplift_check, type: text-check, text: [uplift, data], forbid: [{ detect: email }, { detect: phone }], on_fail: error }
- id: write
  type: llm
  prompt_template:
    - { role: system, text: "Write one entry for each storefront of the list, in its order, none left out, with its recipients, conversions, sales and ROAS. Quote only numbers from the facts." }
    - { role: user, text: "CRM:\n{{#crm.data.digest#}}\nUplift:\n{{#uplift.data.digest#}}\nStorefronts: {{#crm.data.names#}}" }
  structured_output_enabled: true
  structured_output:
    schema:
      type: object
      properties:
        summary: { type: string }
        items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string } }, required: [title, status] } }
      required: [summary, items]
  grounding: { facts: [[crm, data, facts], [uplift, data, facts]], check: numbers, on_fail: output }
- id: end
  type: end
  outputs:
    - { variable: summary, value_selector: [write, structured_output, summary] }
    - { variable: items, value_selector: [write, structured_output, items] }
```
  - In that example `summary` holds the overview with its numbers and each `title` is a storefront with its
    sentence (numbers included) in `status`: the narrative is the run's result, not a sentence about the run.
