# Item 375 round (use-case set, router, economy mode)

- `REPORT.md`: the round's report: cost, rubric scores, the thirteen faults found. Items 378 and later fix them; see the
  pull requests that name item 378.
- `round.sh`, `round2.sh`, `round3.sh`: the three passes of the round (each case in turn, with the wallet floor that stops
  the round), `run.sh`: one case, `rerun-saved.sh`: the saved run of a case again, `capwatch.sh`: the cost cap watcher.
- `proxy.py`: the recording proxy in front of `api.graphrt.com`. It logs every model call (model that answered, tokens,
  balance) and refuses past a cap. The harness is `live_eval::advanced` (`src-tauri/src/agent_builder/live_eval/advanced.rs`).
- The recordings themselves (about 3 MB: transcripts, flows by turn, runs, proxy logs) stay in
  `~/.cache/graphrt-rounds/round-item375-usecases`; the flows of the final agents and the checklists the check made are
  fixtures in `src-tauri/src/agent_builder/brief_check/fixtures/item375-*`, replayed with no model by
  `live_eval::use_case_replay` and `agent_builder::p1_round_tests`.

A round calls real models and costs the owner's money: run one only with the owner's go. The scripts read the router
token from `~/.config/graphrt-secrets/router-e2e-token.sh`, which is not in the repository.
