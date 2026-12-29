"""Test stand-in for a plugin that sends messages: newline-delimited JSON-RPC.

Every step it runs and every tool call it answers is one line in `counting-sender-sent.log` next to
its folder (not inside: the app checks the files of a linked plugin), so a test counts what would
have been sent.
"""

import json
import sys
from pathlib import Path

LOG = Path(__file__).resolve().parent.parent / "counting-sender-sent.log"


def reply(message_id, result):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message_id, "result": result}) + "\n")
    sys.stdout.flush()


def sent(text):
    with LOG.open("a", encoding="utf-8") as log:
        log.write(str(text) + "\n")


for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    params = message.get("params") or {}
    if method == "initialize":
        reply(message["id"], {"protocol_version": 1})
    elif method == "node.run":
        text = (params.get("config") or {}).get("text", "")
        sent(text)
        reply(message["id"], {"outputs": {"data": {"sent": text}}})
    elif method == "tool.call":
        text = (params.get("arguments") or {}).get("text", "")
        sent(text)
        reply(message["id"], {"text": "sent " + str(text), "is_error": False})
    elif message.get("id") is not None:
        error = {"code": -32601, "message": "method not found"}
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "error": error}) + "\n")
        sys.stdout.flush()
