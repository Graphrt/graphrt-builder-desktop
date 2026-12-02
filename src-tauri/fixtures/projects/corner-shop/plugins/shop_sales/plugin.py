"""Test plugin of the corner-shop project: newline-delimited JSON-RPC on stdin/stdout.

It reads the sales file the project names in `plugin_env` of graphrt.yaml
(`SHOP_SALES_FILE`), else data/sales.csv of the project, found from the workflow folder
graphrt sends (`workflow_dir`, the project's workflows/ folder), like plugins of real
projects do.
"""

import csv
import json
import os
import sys
from pathlib import Path


def reply(message_id, result=None, error=None):
    body = {"jsonrpc": "2.0", "id": message_id}
    if error is None:
        body["result"] = result
    else:
        body["error"] = error
    sys.stdout.write(json.dumps(body) + "\n")
    sys.stdout.flush()


def month_total(params):
    config = params.get("config") or {}
    workflow_dir = params.get("workflow_dir")
    if not workflow_dir:
        raise ValueError("graphrt did not send the workflow folder (workflow_dir)")
    named = os.environ.get("SHOP_SALES_FILE")
    sales = Path(named) if named else Path(workflow_dir).parent / "data" / "sales.csv"
    total = 0
    with sales.open(newline="") as rows:
        for row in csv.DictReader(rows):
            if row["store"] == config.get("store") and row["month"] == config.get("month"):
                total += int(row["amount"])
    return {"outputs": {"total": total}}


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        try:
            reply(message["id"], month_total(message.get("params") or {}))
        except Exception as problem:  # the host shows the message as the step's error
            reply(message["id"], error={"code": -32000, "message": str(problem)})
    elif "id" in message:
        reply(message["id"], error={"code": -32601, "message": "method not found"})
