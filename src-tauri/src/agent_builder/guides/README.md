# Builder guides

Each file here adds rules to the agent builder's system prompt for one feature
area. Write them as Markdown bullet points in the same voice as the shared rules
in `../prompt.rs`, then add the file to `DOMAIN_GUIDES` there with `include_str!`.

`reports.md` is the exception: it is added only for jobs that make a report from data
files or fill a deck (`report_job::is_report_job`), together with the worked example
`fixtures/flows/report_from_data.yaml`, so other jobs keep a small prompt.
