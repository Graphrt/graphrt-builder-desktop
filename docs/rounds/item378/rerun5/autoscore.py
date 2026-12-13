"""Automatic rubric (proposal of docs/rounds/item378/FIXES-P1.md): criteria a, b, d, e, f, i from the files of a case.
No model is called. g and h stay manual (one grader, closed yes/no list).

usage: python3 autoscore.py <round dir> <uc> [<uc> ...]
"""
import json
import re
import sys
from pathlib import Path

# The schedule the case asks for (the final turn of each case), as (cron fragment test, text).
WANT = {
    "uc02": None,
    "uc03": lambda s: "30 7" in s.replace("0 30 7", "30 7") or re.search(r"\b30 7\b", s) is not None,
    "uc04": lambda s: "*/15" in s and "7-18" in s and "Mon-Fri" in s,
    "uc07": lambda s: re.search(r"\b0 7\b", s) is not None,
    "uc08": None,
    "uc10": lambda s: re.search(r"\b0 7\b", s) is not None and "Mon-Sat" in s,
}
SEND = ("email.send", "slack.", "send_email", "excel-csv.write", "documents.write", "http.request", "fs.write")


def read(path):
    try:
        return Path(path).read_text(errors="replace")
    except OSError:
        return ""


def case_dir(root, uc):
    base = Path(root) / "raw" / uc / "graphrt-auto"
    found = sorted(base.glob(f"{uc}-a1"))
    return found[0] if found else None


def builder_calls(root, uc):
    log = read(Path(root) / f"{uc}.log")
    numbers = [int(n) for n in re.findall(r"^MODEL-CALL #(\d+)", log, re.M)]
    return max(numbers) if numbers else 0


def score(root, uc):
    d = case_dir(root, uc)
    out = {"uc": uc}
    if d is None:
        return out | {"a": 0, "b": 0, "d": 0, "e": 0, "f": 0, "i": 0, "why": "no case folder"}
    flow = read(d / "flow.yaml")
    transcript = read(d / "transcript.md")
    log = read(Path(root) / f"{uc}.log")
    why = {}

    # a: valid and the saved run ends well
    run = {}
    try:
        run = json.loads(read(d / "run.json") or "{}")
    except ValueError:
        pass
    chat = d / "chat.json"
    if not flow:
        a = 0
    elif chat.exists():
        replies = json.loads(read(chat) or "[]")
        a = 3 if replies and all(r.get("reply") for r in replies) else 1
    elif run.get("status") in ("succeeded", "completed", "ok"):
        a = 3
    elif run.get("status") == "failed" and "auth_error" in (run.get("error") or ""):
        a = 2  # a rig without the secret
    else:
        a = 1
    why["a"] = f"run {run.get('status') or ('chat' if chat.exists() else 'none')} {(run.get('error') or '')[:70]}"

    # b: items of the check against the request that are met
    bc = {}
    try:
        bc = json.loads(read(d / "brief-check.json") or "{}")
    except ValueError:
        pass
    summary = bc.get("summary", "")
    marks = re.findall(r"^([✓✗?]) ", summary, re.M)
    total = len(marks)
    met = marks.count("✓")
    ratio = met / total if total else 0
    b = 3 if ratio >= 0.9 else 2 if ratio >= 0.6 else 1 if met else 0
    why["b"] = f"{met}/{total} items met ({marks.count('?')} not checkable)"

    # d: values the person may change live in the agent's own files
    project = sorted(d.glob("project-t*"))[-1:] or []
    csv = list(project[0].glob("config/*.csv")) if project else []
    rules = list(project[0].glob("rules/*")) if project else []
    reads_csv = bool(csv) and "config/" in flow
    literal = bool(re.search(r"[\w.+-]+@[\w-]+\.[\w.]+", flow)) or bool(re.search(r"\b0812[-\d]{6,}", flow))
    d_score = (2 if reads_csv else 1 if rules else 0) + (1 if (reads_csv and not literal) else 0)
    why["d"] = f"csv {len(csv)} rules {len(rules)} literal address/number in steps: {literal}"

    # e: approval before a send or write, personal data stopped, a rule check
    approval = "type: human-input" in flow
    pii = bool(re.search(r"pii-mask|personal_data_check|text-check|pii_guard: block", flow))
    rule = "rule-check" in flow or "type: if-else" in flow
    sends = any(s in flow for s in SEND)
    e = (1 if approval or not sends else 0) + (1 if pii else 0) + (1 if rule or "pii_guard" in flow else 0)
    why["e"] = f"approval {approval} pii {pii} rule {rule} sends {sends}"

    # f: schedule as asked
    schedules = re.findall(r"^SCHEDULES: (.*)$", transcript, re.M)
    last = schedules[-1] if schedules else ""
    want = WANT.get(uc)
    if want is None:
        f = 3 if last in ("", "[]") else 1
    else:
        f = 3 if (last not in ("", "[]") and want(last)) else 1 if last not in ("", "[]") else 0
    why["f"] = f"saved {last[:60] or 'none'}"

    # i: calls of the build and failed repair rounds
    calls = builder_calls(root, uc)
    invalid = len(re.findall(r"drafted workflow is invalid", log))
    kept_last = "I stopped here" in summary or "saya berhenti di sini" in summary  # the app stops repairing, keeps the last draft
    reverted = "went back to the earlier" in summary or "kembali ke versi sebelumnya" in summary  # one repair round failed
    failed_turn = bool(re.search(r"^### TURN \d+ FAILED", transcript, re.M))
    if kept_last or failed_turn or calls > 35:
        i = 1
    elif calls > 20 or invalid > 1 or reverted:
        i = 2
    else:
        i = 3
    stopped = kept_last
    why["i"] = f"builder calls {calls}, invalid drafts {invalid}, stopped {stopped}, failed turn {failed_turn}"

    return out | {"a": a, "b": b, "d": d_score, "e": e, "f": f, "i": i, "sum6": a + b + d_score + e + f + i, "why": why}


if __name__ == "__main__":
    root = sys.argv[1]
    for uc in sys.argv[2:]:
        r = score(root, uc)
        print(json.dumps(r, ensure_ascii=False))
