# Build from an example of the result

Business users find it easier to show than to explain: "this is last month's data, this is the report I
want". On **New agent**, attach both files:

- the input (a CSV or Excel file): its role is **Example of the input**, as before;
- the result you want (a table, a document, a deck or JSON): its role is **The result I want**. A file
  named like `expected.csv` or `hasil.xlsx` is suggested for it; otherwise you choose the role in the menu.
  There is no new screen.

## What happens

1. The builder drafts the agent. It is told the structure of your result (columns, sections, JSON fields,
   how many figures), never its values. Where the real data comes from (an API, WhatsApp, email and which
   provider) is still asked, not taken from the example.
2. The app copies your files, runs the agent on the example input (`agent_builder::example_pairs`) and
   compares the result with yours. Anything that would send or write outside is only previewed, as in a test run.
3. While they do not match, the builder is given what is missing in plain words and fixes the agent. It stops
   when they match, after 3 fixes, after 60 model calls (the agent's own and the builder's together), when a fix
   changes nothing, or when a fix makes it worse (the better version is kept). The chat says which, and what is left.

## What is compared (no model)

| Checked | How |
| --- | --- |
| Figures | Every figure of your result is in what the agent made, compared by graphrt's `compare_numbers` (rounding both ways, `15k` = `15.000`, `13.2%` = `13.19%`). Extra figures do not count against it. |
| Columns | The header of each table (CSV, each Excel sheet) is there, case and spacing aside. |
| Sections | Markdown headings, titles in capitals and sheet names are there. |
| JSON | The paths of the keys are there (`totals.revenue`, `regions[].name`). |

Not checked: wording, style, order of rows, extra columns. A model is not asked whether the result "looks right".
A workflow that writes your figures into its own steps is a gap of its own: the builder is told to work them out
from the input, so the test does not pass on a copy and fail on next month's data.

## The test kept with the agent

`<app data>/example-cases/<agent id>/example-1/` holds `inputs/`, `expected/`, `workflow.yaml` (the agent's
document, rewritten after every fix), `example.eval.yaml` and a README. Run it with the CLI:

```sh
graphrt eval example.eval.yaml
```

`example.eval.yaml` uses `graphrt eval`'s own assertions (`numbers`, `icontains-all`) on the text the agent gives
back. The app also reads the files the agent writes, which `graphrt eval` does not yet. Recording a run
(`graphrt run --record`, the `recording.jsonl` slot of the folder) so later rounds cost nothing is not wired in
yet: it follows the merge of Graphrt/graphrt#315.

## Cost

An example build makes one real run of the agent per round and one builder call per fix. The chat note and the
progress line say how many rounds it took; use a cheap model while you try it.
