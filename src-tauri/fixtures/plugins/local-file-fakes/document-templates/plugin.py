"""Test stand-in for document-templates: newline-delimited JSON-RPC on stdin/stdout.

Like the real plugin, `render_pdf` with a template of your own reads it only from the folders of
DOCUMENT_TEMPLATES_INPUT_DIRS (a relative path against the first one, nothing outside them) and
saves the document in DOCUMENT_TEMPLATES_OUTPUT_DIR, with the real plugin's words when a folder
is not set. It reports the folders it was given, so tests can check them.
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


def render_pdf(params):
    config = params.get("config") or {}
    inputs = [item.strip() for item in os.environ.get("DOCUMENT_TEMPLATES_INPUT_DIRS", "").split(",") if item.strip()]
    output = os.environ.get("DOCUMENT_TEMPLATES_OUTPUT_DIR")
    if not inputs:
        raise ValueError(
            "setup_required: Set DOCUMENT_TEMPLATES_INPUT_DIRS to the directories (comma-separated, absolute) "
            "that input files may be read from"
        )
    if not output:
        raise ValueError("setup_required: Set DOCUMENT_TEMPLATES_OUTPUT_DIR")
    template = Path(config["template"])
    if not template.is_absolute():
        template = Path(inputs[0]) / template
    real = template.resolve()
    if not any(real.is_relative_to(Path(folder).resolve()) for folder in inputs):
        raise ValueError("invalid_input: the template is outside DOCUMENT_TEMPLATES_INPUT_DIRS")
    document = Path(output) / config.get("output_name", "document.pdf")
    document.write_text(real.read_text().upper())
    data = {"path": str(document), "input_dirs": inputs, "output_dir": output}
    return {"outputs": {"data": data}}


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        try:
            reply(message["id"], render_pdf(message.get("params") or {}))
        except Exception as problem:  # the host shows the message as the step's error
            reply(message["id"], error={"code": -32000, "message": str(problem)})
    elif "id" in message:
        reply(message["id"], error={"code": -32601, "message": "method not found"})
