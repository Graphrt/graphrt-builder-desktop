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
    brand or store) is not one table: the first row of a block names the block in the first column and the rows
    after it (`Email`, `WA`, ...) carry only labels that repeat in every block. Read it with the `header_row`
    the line gives and pass its rows as a `rows` table named `<table>`: the app adds a query `<table>_blocks`
    first in `queries` (columns `block`, `storefront`, `channel`, `pos` and the sheet's columns, in the order
    of the sheet). Read `<table>_blocks` in your SQL, for example `SELECT storefront, channel, "Total Converted"
    FROM summary_blocks WHERE channel = 'Total'`, and never filter the raw table by a label; do not write that
    query yourself.
  - Keep the SQL flat: one query per metric that reads its table directly (`FROM <table>`) and selects every column
    a later query needs under that name (an earlier query has only the columns it SELECTs), and a closing `sql`
    that only builds the facts struct from those results, one subquery each:
    `SELECT {'brands': coalesce((SELECT list({'brand': brand, 'gmv': gmv} ORDER BY gmv DESC) FROM per_brand), [])} AS facts` (a list is written `coalesce(list(...), [])`: over no rows `list` is NULL, and a rule that asks for the length of NULL stops the run with an error).
    Name a column as it is written in the attached file's structure; a column in `drop_columns` is gone, so
    drop only personal data the SQL never reads; write `t.column` when two tables share the name.
  - Never pass raw rows to a model. Every `duckdb.query` step a model step reads gets its own `text-check` (its
    `text: [<that step>, data, value]`): one check on one SQL step does not cover another's output, and a free-text
    column (a coupon name) can hold an email even when no column is named like one. Put a `text-check` with `forbid: [{ detect: email }, { detect: phone }]`
    and `on_fail: error` on the facts before the first model step.
    The step that reads only `config/settings.csv` (the owner's own table: the recipient, the channel) gets none: those
    values are the owner's, not the people's, and the sending steps read them. A model step never reads an address or a
    number of that table in its text (it does not need them to write the report).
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
  - A number belongs to the grain of the query that made it. When the narrative has one entry per country (store,
    brand), every fact the model is told for those entries has that column (`'country': country` in its object, grouped
    by it); a fact with no such column is told only for the overall summary, and the instruction says so. Segments per
    country are a query grouped by country and segment. Never put two queries of many rows side by side with a
    `CROSS JOIN` (each country would come out once per segment): join them on the country, or take the segments of
    a country from a subquery on that country, or build each list from its own subquery.
  - "Customers" are counted from the column of the person (`count(DISTINCT customer_email)`, hashed in
    `hash_columns`, never dropped), not from an order number (`increment_id`, `order_id`): that counts orders. With only
    an order number in the files, call the number orders and say in your opening sentences that customers cannot be
    counted from these files.
  - Every query that reads a data file says which month and which brands it counts: a file often holds more than one
    month and more than one brand or store (`DF`, `brand`), and a count over all of them is a number nobody asked for
    that the number check cannot see (it is in the data). Compare the date column with the month input in the `WHERE`
    of each query (`strftime(CAST(<date> AS DATE), '%Y-%m') = $month`, with the `month` param on the step), segments and
    channels included, and filter or group by the brand or store column (`WHERE DF IN (...)` with the values the person
    named; when the request names none, a `text-input` start input read as a param and a question under Questions asking
    which values the report covers: the structure line says how many values the column has, never guess which ones).
    A number of orders is `count(DISTINCT <order id>)`, not `count(*)` of the order lines, and is named `orders` only then.
  - Every attached file the step declares as a table is read by a query. A table nothing reads is an error: read it
    for the part of the report it is for (the person gave the file for a reason), or take its table and `file` input out.
  - A filter on a brand or store column uses the values the file holds (the structure line lists some): `DF IN ('Aurora Run')`
    over values like `AuroraRun.id` keeps no row. Each `file` input is labelled after the kind of the file it takes
    (Excel, CSV, Parquet, PowerPoint) and a step reads only an input of its kind: sheets of a workbook are never read
    through the input labelled as the deck. The app turns on `report_unchanged` of the deck fill when the plugin has it:
    texts the fill leaves as the template has them that still name a month or figures come back as flags in `flags`.
  - Money: when a file holds the sales of several markets (a `Country` column with more than one value), each market
    has its own currency. Ask under Questions which currency each market uses and whether the report is in one currency
    (for example USD), keep each market's currency and rate in the config (an `env` value or a small table of rates,
    never a number typed into the SQL), name every amount with its currency (`gmv_local`, `gmv_usd`, `sales_idr`, never a
    bare `gmv` or `sales`), and never add amounts of different markets before converting them. The money a workbook
    already holds in USD keeps its own name (`crm_sales_usd`). In the narrative every amount is followed by its
    currency code.
  - Facts that come out empty must stop the run, not fill a deck with nothing: the `rule-check` has a rule with
    `severity: error` for each list the report is made of (`when: facts.storefronts | length == 0`, and one that
    compares the length with the number of storefronts or segments the person named).
    Only `on_fail: error` stops the run (`on_fail: output` reports the flags and goes on): a `rule-check` with
    these rules has `on_fail: error`. Other `severity: error` rules (a total that does not match) that should
    show in the result instead go in a second `rule-check` with `on_fail: output`.
  - A rule reads and quotes only keys the SQL of the facts gives (`facts.stores`, and `{{ facts.month }}` only when
    the SELECT has `'month': $month`): the example's "for {{ facts.month }}" is not for every report, and a rule
    that names a key the facts lack fails the first run.
  - A check between sources ("the total Email + WA must equal the total CRM") compares a number from each source the
    person named: the CRM summary file's total against the total counted in the transactions, each from its own
    table. Two numbers counted from one table check nothing. The rule has the shape of the sentence: for "Email + WA equals the CRM total" it compares the sum of the two
    parts (`a + b`, or one fact named after both) with the total of the other source, never one part with another
    part or with the total. When the second source is not in the message or the
    attached files, say so in the opening sentence and ask under Questions which file holds it.
  - The person's quality rules (a target missed, a number that must not be negative, too few orders) go in
    a `rule-check` over the facts, apart from the empty-facts rules above.
  - A report "per brand" or "per store" groups every number by that column (`GROUP BY` the brand or store
    column) and the facts hold one entry per brand. When the person names the brands, stores or countries
    the report covers, filter to them in the SQL (`WHERE brand IN (...)`): exports often hold others too.
  - Several brands or stores: one model step over all of them with `attribution`, or an `iteration` over
    the facts' list when each needs its own deck or long text.
  - Fill last month's deck with `pptx-template.fill`: `template: "uploads/{{#start.<deck input>#}}"`,
    `values` read by the deck's marks (`{{month}}`, `{{list:highlights}}` for a list, `{{table:rows}}` for
    table rows given as lists of cells), `map` only for a deck without marks, and an `output_name` with the
    month. A deck without marks needs the map: write it as an object under `map:` of the step, from the
    deck's structure lines only (a slide `title`, a table's header and `row names`, a labelled paragraph), never a
    label the lines do not show. One rule per kind of slide, `for_each` a list of `values` (one item per country)
    with the title written as `Concept Level - Aurora Run {{code}}: CRM Contributions`; a table by
    `find: { contains: <a header cell> }`, `label_column`, `first_column` and `rows` whose keys are the row names
    and whose values are lists of cells (`{{crm.total}}`); a box by `find: { starts_with: ... }` with `text`, or
    `paragraphs: [{ section: "Overall performance:", text: ... }]` under a labelled paragraph. Make the item
    fields with a `duckdb.query` fact whose rows hold exactly the fields the map reads. When a place has no number
    to fill it, leave it out and say so; never invent a mapping. The deck is saved in `reports/` and offered as a download.
  - A map for a deck without marks covers every kind of place the deck has, not only the table and the first
    paragraph: the title with the month, the headline of each slide, each labelled section of the narrative, the campaign
    slides and the summary slide. Every text the map does not fill stays as last month's, and the deck then says two
    periods at once (a title of September over the numbers of October). When a slide has no number to fill it, leave it
    out and say in your opening sentences which slides the deck keeps as they were; the app lists the slides the map does
    not reach and asks which numbers belong there.
  - A report has no separate "Write the run report" step (the run outputs rule above does not apply): that step
    wrote "prepared for 7 brands" and the report's own numbers never reached the run's result. The grounded
    narrative step returns `summary` (the overview of the report, with its key numbers) and `items` (one object per
    brand, store or storefront: `title` its name, `status` its sentence with its numbers), and the `end` outputs
    point straight at those fields, so the person reads the report itself after the run.
    `summary` opens with what the report found (the month and its main numbers), never with how many blocks,
    rows or files were read ("Template blocks found: 7"). The `end` outputs have no counters of a different job
    (`messages_sent`, `places_found`).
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
    listed, ask in Questions which columns hold what the report needs. A deck without marks needs a map of what
    goes where: write it yourself from the deck's structure lines (the app also writes the part for the slides that
    repeat per country and for the tables). Never ask the person for a template map, marks or placeholders: they
    cannot answer it. When something in the deck has no number to fill it, ask in the person's words which number
    goes in which slide or table ("which figure should the second slide show?").

- A deck with a slide of the best and the worst campaign of each country (a label such as "MOST PERFORMING CAMPAIGN" over a name and lines such as `Topic:`, `Open rate:`) is filled only after the person says which figure orders the campaigns and which column is the topic: that question is asked for you. When they answer, add a `duckdb.query` step `campaign_slides` with the output `campaign_slides`: a list with one entry for each country, `{ code, best: { name, topic, <the deck's lines as keys: open_rate, ctr, conversion> }, worst: { ... } }`, the best and the worst by the figure they named and the topic from the column they named, read from the campaign sheet (the country is in the campaign's name or in a column). Every market of the deck gets an entry: a campaign whose name carries no code of a market (`DF` in place of `ID`) belongs to the market that the sheet's own column names (a `DF` or brand column such as `AuroraRun.id`), so read the code from that column when the names do not all carry one, and when the sheet has no such column, join the campaign's name with another attached file that names the market of each campaign (a transactions export with a campaign and a country column); a market with no campaign at all is left out. A line whose figure the sheet does not have is left out of the entry, so the deck keeps its text. The app then adds the rule of the map that fills the boxes; do not write it.
