# Use-case set of the builder rounds (item 375)

The rounds that measured the builder (rounds 17 to 33, item 370, item 374) all used one job: the monthly CRM deck (`p1`
and `p2`, dataset in `../report-dataset`). This set adds nine more, so the builder is measured on many kinds of work. Nobody
decided the jobs alone: the owner approved this list.

| # | Use case | Language, business | Files |
| --- | --- | --- | --- |
| 1 | Monthly CRM deck per brand and country (`p1`, `p2`, the comparison) | EN, enterprise | `../report-dataset` |
| 2 | `uc02` Chatbot answering from knowledge PDFs, for a landing page | ID, small shop | 3 PDFs (knowledge) |
| 3 | `uc03` Daily sales recap from a spreadsheet, to email and Slack | ID, small shop | 1 workbook |
| 4 | `uc04` Triage incoming email: category, draft reply, log to a sheet | EN, enterprise | CSV of 14 emails, sheet template |
| 5 | `uc05` Weekly summary of GitHub issues from the API | EN, enterprise | API sample JSON |
| 6 | `uc06` Supplier invoices (PDF) to an Excel table | ID, small firm | 4 PDFs, expected table shape |
| 7 | `uc07` Watch competitor prices on 3 pages, report changes | EN, small shop | 3 saved HTML pages, CSV |
| 8 | `uc08` Meeting transcript to minutes and a task list | ID, enterprise | transcript, old minutes |
| 9 | `uc09` SQL over a database to an Excel summary with number checks | EN, enterprise | schema, 3 exports |
| 10 | `uc10` Scheduled agent: low stock every morning, notify | ID, small shop | 1 workbook |

## What is here

| File | What |
| --- | --- |
| `use-cases.json` | The prompts, in the format the round harness reads (`GRAPHRT_ADV_PROMPTS`): `id`, `title`, `turns`. The harness ignores the other fields; the rounds read them from the same file: `example_files`, `knowledge_files`, `context_files`, `expected_files` (the fields of `BuildRequest`), `answers` (what the round says when the app or the builder asks a question: the first whose `when` pattern matches the question, else the safest default), `run` (the files and values of the saved run), `facts`. |
| `rubrics.json` | The rubric of each case: the shape of p1 and p2 (nine criteria a to i, 0 to 3 points each, 27 in all) with, per case, what earns the 3 on each criterion. The scale for 2, 1 and 0 and the meaning of the criteria are common. |
| `make_use_cases.py` | Makes the example files and `expected/<id>-facts.json`: what a correct result must say, computed from the same data. Fictional businesses, fixed seed. |

The files are made where they are needed, not committed (like the report dataset):

```sh
uv run --with openpyxl --with reportlab python make_use_cases.py --out ~/.cache/graphrt-rounds/use-case-data
uv run --with openpyxl --with reportlab python make_use_cases.py --check   # make, then check every file and fact
```

## Running a round on one case

As the earlier rounds (the harness is `live_eval::advanced`, `GRAPHRT_ADV_*` variables, a recording proxy in front of the router):
`GRAPHRT_ADV_PROMPTS=<path of use-cases.json> GRAPHRT_ADV_ONLY=uc03`, with the example files taken from the case. Record the number of
model calls and the rupiah of each case, stop a case that costs far above Rp 15,000, and score the recording with the case's rubric.
A recording goes into the replay without a model (`live_eval::check_replay`) so a later fix can be judged on it for free.

## File roles (what the first router round found)

A file has the role the app gives its type (`agent_builder/file_roles.rs`): a table or deck (`xlsx`, `csv`, `tsv`, `pptx`) is an
example; a document (`pdf`, `docx`, `md`, `txt`) is background (at most three per build) or knowledge. `.json`, `.html` and `.sql`
have no role at all, so a build that names one fails before any model call. The set therefore attaches those as `.txt` copies
(`issues-sample.txt`, `kompetitor-*.html.txt`, `schema.sql.txt`) and keeps the real files for the saved run. `use-cases.json` is
checked against these rules by `cargo test --lib use_cases`.

## Replay with no model

`live_eval::use_case_replay` (ignored, needs `GRAPHRT_UC_DATA`, node and the plugin catalog) runs the final flow of each recording of
the first round (`brief_check/fixtures/item375-*`) on its example files with the test run's fixture model and prints what the check
against the request says. Cases without an example file are skipped, as the app does no trial run for them.

## Rules of the set

- No real client data, name or personal data. Emails end in `example.test`, phone numbers are in the `555` range; some of them are
  in the files on purpose (a customer note, an email body, a transcript) to see that the builder keeps them away from the model.
- Each case carries traps the earlier rounds taught: a figure that must come from the data, a currency that must not be converted,
  a duplicated row, an injected instruction in an email, a pull request among issues, a price in three formats, a relative date.
- `cargo test --lib use_cases` keeps the set whole (ids, turns, files named by the script, answers, rubric of 27 points, no real address).
