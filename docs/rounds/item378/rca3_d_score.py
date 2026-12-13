"""Criterion d of `autoscore.py` (values the person may change live in the agent's own files), computed on the final flow
of each case of a recorded round before and after the app's move of addresses to `config/settings.csv` (RCA-3).

usage: python3 rca3_d_score.py <round dir> <folder GRAPHRT_RCA_OUT of rca_literals> <uc> [<uc> ...]

The formula is autoscore's: 2 when the agent has a `config/*.csv` and its flow reads `config/`, else 1 when it has rules
files, else 0; plus 1 when the file is read and no address or phone number is written in the flow. One difference: the file
is looked for where the harness keeps it (`workspace/agent-files/<id>/config/`), not in the `project-t*` dump, which has
none; autoscore.py gives those agents d = 1 for that reason. After the move the file has the rows the app made too, so an
agent that had none now has one.
"""
import re
import sys
from pathlib import Path


def literal(flow: str) -> bool:
    return bool(re.search(r"[\w.+-]+@[\w-]+\.[\w.]+", flow)) or bool(re.search(r"\b0812[-\d]{6,}", flow))


def d_score(flow: str, has_csv: bool, has_rules: bool) -> int:
    reads_csv = has_csv and "config/" in flow
    return (2 if reads_csv else 1 if has_rules else 0) + (1 if (reads_csv and not literal(flow)) else 0)


def main(root: str, out: str, cases: list[str]) -> None:
    for uc in cases:
        case = Path(root) / "raw" / uc / "graphrt-auto" / f"{uc}-a1"
        flow_file = case / "flow.yaml"
        if not flow_file.exists():
            continue
        flow = flow_file.read_text(errors="replace")
        own_csv = bool(list(case.glob("workspace/agent-files/*/config/*.csv")))
        rules = bool(list((sorted(case.glob("project-t*")) or [case])[-1].glob("rules/*")))
        after_file = Path(out) / f"{uc}-after.yaml"
        after = after_file.read_text(errors="replace") if after_file.exists() else flow
        made_rows = after_file.exists()
        print(
            f"{uc}: d before {d_score(flow, own_csv, rules)}, after {d_score(after, own_csv or made_rows, rules)} "
            f"(file {'yes' if own_csv else 'no'}, rows made by the app {'yes' if made_rows else 'no'}, "
            f"address written in the flow before: {literal(flow)}, after: {literal(after)})"
        )


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
