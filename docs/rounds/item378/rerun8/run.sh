#!/bin/bash
# usage: run.sh <ucNN> <round floor micro> <case build floor micro> <case run floor micro>   (uc01 = report p2 of the report rounds)
D=$HOME/.cache/graphrt-rounds/round-item378-rerun8; mkdir -p $D/raw/$1
export GRAPHRT_EVAL_PROVIDER=graphrt GRAPHRT_EVAL_MODEL=graphrt-auto GRAPHRT_EVAL_ATTEMPTS=1
export GRAPHRT_EVAL_ROUTER_URL=http://127.0.0.1:18377/v1
export GRAPHRT_ADV_OUT=$D/raw/$1 GRAPHRT_EVAL_RUN=1 GRAPHRT_ADV_LIMIT=40
export GRAPHRT_ADV_WALLET_FLOOR=$2 GRAPHRT_ADV_BUILD_FLOOR=$3 GRAPHRT_ADV_RUN_FLOOR=$4
export GRAPHRT_ADV_MODE=economy GRAPHRT_BUILDER_REASONING_EFFORT=low
if [ "$1" = uc01 ]; then
  export GRAPHRT_ADV_PROMPTS=$HOME/.cache/graphrt-rounds/prompts.json GRAPHRT_ADV_ONLY=p2
  export GRAPHRT_REPORT_DATA=$HOME/projects/Works/report-builder-eval/data GRAPHRT_REPORT_EXAMPLES=1
else
  export GRAPHRT_ADV_PROMPTS=$HOME/.cache/herring-378/main-wt/src-tauri/fixtures/use-cases/use-cases.json
  export GRAPHRT_UC_DATA=$HOME/.cache/graphrt-rounds/use-case-data GRAPHRT_REPORT_DATA=$HOME/.cache/graphrt-rounds/use-case-data
  export GRAPHRT_ADV_ONLY=$1 GRAPHRT_UC_CONTEXT_FOR_EXAMPLES_UNSET=1
fi
unset AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY AWS_PROFILE
export CARGO_BUILD_BUILD_DIR=$HOME/.cache/herring-378/build CARGO_TARGET_DIR=$HOME/.cache/herring-378/target
cd $HOME/.cache/herring-378/main-wt/src-tauri
cargo test --lib agent_builder::live_eval::advanced::live_eval_advanced -- --ignored --exact --nocapture > "$D/$1.log" 2>&1
echo "exit $?" > $D/$1.end
