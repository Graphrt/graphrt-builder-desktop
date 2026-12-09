# Fictional CRM report dataset

`make_dataset.py` makes the files the report builder's fixture tests run on: a transactions CSV (37 columns), an order-line
Parquet, three workbooks and last month's deck, for a fictional brand (Aurora Run, Kestrel Retail Group). The numbers are
random with a fixed seed and consistent with each other; emails use `example.test` and phone numbers the `555` fiction
range. There is no client data in it, so there is nothing to keep out of the repository: the files are not committed,
they are made where they are needed.

```sh
uv run --with openpyxl --with pyarrow --with python-pptx python make_dataset.py --out /tmp/report-data --small
GRAPHRT_REPORT_DATA=/tmp/report-data/data cargo test --manifest-path ../../Cargo.toml --lib -- fixture_run revision_trial dry_run
```

`--small` makes a tenth of the customers (about 2,000 order lines, 1 MB); without it the dataset is 8 MB. The tests assert
shapes, not the exact numbers, so they pass on either. CI makes the small one (`.github/workflows/fixtures.yml`).
