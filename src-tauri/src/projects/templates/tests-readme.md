# Tests

`{slug}.eval.yaml` is a test of this agent for `graphrt eval` (the CLI built with the `eval` feature, which the
published release and container image have). It runs the workflow on sample files and checks its output with
assertions, with no person in the loop.

1. Put a small sample of each input file in `tests/data/` (a month of the export is enough). Use data that holds no
   personal data: the files are kept next to the tests.
2. Run it from this folder:

   ```sh
   graphrt eval tests/{slug}.eval.yaml
   ```

3. Once a run gives numbers you have checked by hand, write them down as `expected` values or `contains` assertions
   in the test (the facts of the month, the number of countries), so a later change to a query or a rule that moves
   a number fails the test.

The assertions the app wrote are about the output shape (no forbidden marks, nothing flagged as unsupported). They
do not check numbers: only you know the right ones for your data. The model steps run for real unless you give the
suite recorded answers (`providers:` with a replay file, see the graphrt docs on replaying model responses).

This file is written once, when the agent is built. The app never changes it afterwards.
