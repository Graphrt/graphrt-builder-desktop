`fact-set` - figures with ids and sources; outputs `facts`, `listing` (`[[id]] label: value` lines for a prompt):
```yaml
facts: [{ id: won_value, label: Value of the deals won, value: [totals, won_value], unit: IDR, source: { query: "sum of value where won", file: deals.csv, column: value } }]
```
A model step cites them: `grounding: { check: numbers, cite: { facts: [<fact-set id>, facts], allow: ["2026"] } }`; extra outputs `sources`, `text` (markers removed).

