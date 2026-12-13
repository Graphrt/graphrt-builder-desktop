"""Test stand-in for browser-automation: newline-delimited JSON-RPC on stdin/stdout.

`open` reports whether it was asked for a visible, framed window (`headed`, `highlight`) and whether
the process it runs on knows the screen (`DISPLAY`), so a test can check what a watched run does.
"""

import json
import os
import sys


def reply(message_id, result=None, error=None):
    body = {"jsonrpc": "2.0", "id": message_id}
    if error is None:
        body["result"] = result
    else:
        body["error"] = error
    sys.stdout.write(json.dumps(body) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        config = (message.get("params") or {}).get("config") or {}
        data = {
            "headed": config.get("headed", False),
            "highlight": config.get("highlight", False),
            "display": os.environ.get("DISPLAY", "none"),
        }
        reply(message["id"], {"outputs": {"data": data}})
    elif "id" in message:
        reply(message["id"], error={"code": -32601, "message": "method not found"})
