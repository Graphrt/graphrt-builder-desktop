"""Test stand-in for a plugin that sends files (whatsapp-web.send_file): newline-delimited JSON-RPC.

It takes a file the way that plugin's `lib/attachment.mjs` does: the path must be absolute and,
with symlinks resolved, inside one of the folders of FILE_SENDER_ALLOWED_FILE_DIRS. Nothing is
sent: it reports the file it read and the folders it was given.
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


def send_file(params):
    config = params.get("config") or {}
    allowed = [item.strip() for item in os.environ.get("FILE_SENDER_ALLOWED_FILE_DIRS", "").split(",") if item.strip()]
    source = Path(config["file"])
    if not source.is_absolute():
        raise ValueError("invalid_input: `file` must be an absolute path or an https URL")
    if not allowed:
        raise ValueError("invalid_input: Local files are disabled: set FILE_SENDER_ALLOWED_FILE_DIRS")
    real = source.resolve()
    if not real.is_file():
        raise ValueError(f"not_found: File not found: {source}")
    if not any(real.is_relative_to(Path(folder).resolve()) for folder in allowed):
        raise ValueError(f"invalid_input: {source} is outside FILE_SENDER_ALLOWED_FILE_DIRS")
    data = {"sent": real.name, "bytes": real.stat().st_size, "allowed_dirs": allowed, "path": str(real)}
    return {"outputs": {"data": data}}


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        try:
            reply(message["id"], send_file(message.get("params") or {}))
        except Exception as problem:  # the host shows the message as the step's error
            reply(message["id"], error={"code": -32000, "message": str(problem)})
    elif "id" in message:
        reply(message["id"], error={"code": -32601, "message": "method not found"})
