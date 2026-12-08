# Example of {agent}

The input files and the result you gave as an example, kept with the agent as a test.
Run it again with the `graphrt` command line whenever the agent changes.

```sh
# Does the agent still make the result of the example? (calls the model of the workflow)
graphrt eval example.eval.yaml

# The same run without a model, from the calls recorded earlier (when recording.jsonl is here)
graphrt run workflow.yaml --input <name>=inputs/<file> --replay recording.jsonl
```

`example.eval.yaml` checks the figures and the structure (columns, sections) of your example
result against what the agent gives back. Words, style and the order of rows are not checked.
A replay needs no key and costs nothing; record again with `--record recording.jsonl` after the
workflow's prompts change.
