"""Test stand-in for pptx-template: newline-delimited JSON-RPC on stdin/stdout.

Like the real plugin it reads the template from the folders of PPTX_TEMPLATE_INPUT_DIRS (a
relative path against the first one, nothing outside them) and saves the deck in
PPTX_TEMPLATE_OUTPUT_DIR, returning its absolute path as `deck`. It also reports what it was
given, so tests can check the folders and `workflow_dir` the host sends.
"""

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


def fill(params):
    config = params.get("config") or {}
    inputs = [item.strip() for item in os.environ.get("PPTX_TEMPLATE_INPUT_DIRS", "").split(",") if item.strip()]
    output = os.environ.get("PPTX_TEMPLATE_OUTPUT_DIR")
    if not inputs or not output:
        raise ValueError("setup_required: PPTX_TEMPLATE_INPUT_DIRS and PPTX_TEMPLATE_OUTPUT_DIR")
    template = Path(config["template"])
    if not template.is_absolute():
        template = Path(inputs[0]) / template
    real = template.resolve()
    if not any(real.is_relative_to(Path(folder).resolve()) for folder in inputs):
        raise ValueError("not_found: the template is not in the allowed folders")
    deck = Path(output) / config.get("output_name", "deck.pptx")
    deck.write_text(real.read_text().upper())
    data = {
        "deck": str(deck),
        "input_dirs": inputs,
        "output_dir": output,
        "workflow_dir": params.get("workflow_dir"),
    }
    return {"outputs": {"data": data}}


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        try:
            reply(message["id"], fill(message.get("params") or {}))
        except Exception as problem:  # the host shows the message as the step's error
            reply(message["id"], error={"code": -32000, "message": str(problem)})
    elif "id" in message:
        reply(message["id"], error={"code": -32601, "message": "method not found"})
