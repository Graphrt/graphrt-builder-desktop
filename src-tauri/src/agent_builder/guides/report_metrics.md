- The numbers of a report come from the data and the person's words, not from a fixed list. A report from a table of
  transactions can have these parts, each computed by its own query and put in the facts; build the ones the request
  names and the columns of the attached files allow, and name in your opening sentences the parts the data could give
  that you left out (the app also asks the person which of them they want):
  - **Customers who acted**: `count(DISTINCT <customer column>)` over the rows where an event column is true (opened,
    read, clicked, converted). Say in the query's name what an event is. A channel is a column or a value of a column,
    and the sum of channels is not their union when one customer used both: count the union once.
  - **Previous period**: the same queries for the month before, from a second param computed in the SQL
    (`strftime(CAST($month || '-01' AS DATE) - INTERVAL 1 MONTH, '%Y-%m')`), and a change column
    (`round((this - previous) / nullif(previous, 0), 4)`). The text says "up" or "down" and never writes a minus sign after
    "by". With no rows for the previous month the change is `NULL` and the text says there is nothing to compare with.
  - **Contribution of a source or channel**: per source column, its share of the customers and of the sales, and the
    overlap when a customer has two (count them under both and say so).
  - **Campaigns**: per campaign column, recipients, converted customers and sales, ordered by sales, with the best and
    the weakest named. A campaign with no sales is listed, not left out.
  - **Promotions**: the share of the orders that used a promotion or a discount column and the most used ones. Never
    quote a code that holds an email address or a phone number: group by the label, hash the rest.
  - **Products**: the top product lines or SKUs by units or sales, from the product column.
  - **Segments**: per segment column, customers, orders and the sales; when the data has events, also the share that
    converted.
  - Give every money amount a currency in its name, every ratio as a ratio (`0.1816`, the text shows 18.16%), and every
    count as an integer.
  - A run input that holds several values separated by commas (brands, storefronts, countries) is typed by a person,
    often with a space after each comma: split it and trim each value (`list_transform(string_split($brands, ','),
    x -> trim(x))`), then compare. Without the trim only the first value matches and the run stops on "only 1 of 5
    countries" (round 22).
  - Money of several markets (a `Country` column and an amount in each country's own currency) is converted with the
    rates the person gave, kept in the project file `config/markets.csv` (header `country,currency,rate_to_usd`; a rate
    is how many USD one unit of the currency is worth; one row for each value of the market column). Declare it as a
    table of the `duckdb.query` step, `tables: { markets: { path: config/markets.csv } }`, and join table `markets`
    on the country, reading the rate as `TRY_CAST(m.rate_to_usd AS DOUBLE)` (a rate not given yet is empty, and an empty column is text): the SQL cannot read files itself (`read_csv(...)` is refused: "file system operations are
    disabled"). Never write a rate in a query, an input or a prompt. A market with no rate gets no converted amount
    and is flagged, not guessed. When the person gives rates in a message, answer with the whole file in one fenced
    block that starts with ```csv (header and one row per market), after the document; the app writes it to the folder.
