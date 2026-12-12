#!/bin/bash
# the saved runs of use cases whose first run got a harness input that did not fit (a date written "test"): the same saved flow, inputs from the case
D=$HOME/.cache/graphrt-rounds/round-item375-usecases
for UC in "$@"; do
  X=$(ls -d $D/raw/$UC/graphrt-auto/*); cp $X/run.json $X/run-prev.json
  GRAPHRT_EVAL_PROVIDER=graphrt GRAPHRT_EVAL_MODEL=graphrt-auto GRAPHRT_EVAL_ROUTER_URL=https://api.graphrt.com/v1 \
  GRAPHRT_ADV_PROMPTS=$HOME/projects/orca/workspaces/graphrt-builder-desktop/cetacean/src-tauri/fixtures/use-cases/use-cases.json GRAPHRT_UC_DATA=$HOME/.cache/graphrt-rounds/use-case-data GRAPHRT_UC_CASE=$UC GRAPHRT_ADV_DIR=$X \
  GRAPHRT_BUILDER_REASONING_EFFORT=low \
  bash -c "cd $HOME/projects/orca/workspaces/graphrt-builder-desktop/cetacean/src-tauri && cargo test --lib agent_builder::live_eval::advanced::live_eval_run_saved -- --ignored --exact --nocapture" > $D/rerun-$UC.log 2>&1
  grep -E "^RUN" $D/rerun-$UC.log | cut -c1-300
done
