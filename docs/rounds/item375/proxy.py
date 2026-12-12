"""Pass-through logging proxy in front of the real Graphrt router (item 374 round).

Every request goes to PX_UPSTREAM unchanged. For chat completions it records the model asked for and the
router's answer (served model, provider, fallback, tier, usage) in PX_LOG (JSONL), and it refuses a new chat
call with the router's own 402 `insufficient_credit` when the money spent since PX_W0 plus a margin would pass
PX_CAP_MICRO. The wallet is read from the router before each chat call (micro rupiah).

env: PX_PORT, PX_UPSTREAM (https://api.graphrt.com), PX_LOG, PX_W0, PX_CAP_MICRO, PX_MARGIN_MICRO,
     PX_MARGIN_BIG_MICRO (unpinned graphrt-auto calls: a first draft may be Opus), PX_TAG (current phase).
"""
import http.client
import json
import os
import ssl
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

UP = urllib.parse.urlparse(os.environ.get("PX_UPSTREAM", "https://api.graphrt.com"))
LOG = os.environ["PX_LOG"]
W0 = int(os.environ["PX_W0"])
CAP = int(os.environ["PX_CAP_MICRO"])
MARGIN = int(os.environ.get("PX_MARGIN_MICRO", "6000000000"))
MARGIN_BIG = int(os.environ.get("PX_MARGIN_BIG_MICRO", "12000000000"))
TAG_FILE = os.environ.get("PX_TAG_FILE", "")
CTX = ssl.create_default_context()
lock = threading.Lock()
counter = [0]
HOP = {"host", "connection", "keep-alive", "transfer-encoding", "accept-encoding", "content-length", "proxy-connection"}


def tag():
    try:
        return open(TAG_FILE).read().strip() if TAG_FILE else ""
    except OSError:
        return ""


def record(row):
    with lock:
        with open(LOG, "a") as f:
            f.write(json.dumps(row) + "\n")


def upstream():
    return http.client.HTTPSConnection(UP.hostname, UP.port or 443, context=CTX, timeout=600)


def wallet(auth):
    conn = upstream()
    try:
        conn.request("GET", "/v1/wallet", headers={"Authorization": auth})
        r = conn.getresponse()
        body = r.read()
        if r.status != 200:
            return None
        return int(json.loads(body)["personal"]["available_micro"])
    except Exception:
        return None
    finally:
        conn.close()


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def send_json(self, code, obj):
        b = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def forward(self, method):
        n = int(self.headers.get("Content-Length", 0) or 0)
        raw = self.rfile.read(n) if n else b""
        hdr = {k: v for k, v in self.headers.items() if k.lower() not in HOP}
        chat = method == "POST" and self.path.endswith("/chat/completions")
        row = None
        if chat:
            with lock:
                counter[0] += 1
                k = counter[0]
            body = json.loads(raw or b"{}")
            low = {a.lower(): b for a, b in self.headers.items()}
            w = wallet(self.headers.get("Authorization", ""))
            spent = (W0 - w) if w is not None else None
            first_draft_like = body.get("model") == "graphrt-auto" and not low.get("x-graphrt-pin-tier")
            margin = MARGIN_BIG if first_draft_like else MARGIN
            msgs = body.get("messages") or []
            system = msgs[0].get("content") if msgs and msgs[0].get("role") == "system" else ""
            if isinstance(system, list):
                system = "".join(p.get("text", "") for p in system if isinstance(p, dict))
            row = {
                "k": k, "t": time.time(), "phase": tag(), "model": body.get("model"),
                "session": low.get("x-graphrt-session"), "pin_tier": low.get("x-graphrt-pin-tier"),
                "fit_output": low.get("x-graphrt-fit-output"), "task": low.get("x-graphrt-task"),
                "reasoning_effort": body.get("reasoning_effort"), "max_tokens": body.get("max_tokens"),
                "response_format": (body.get("response_format") or {}).get("type"),
                "messages": len(msgs), "request_chars": len(raw), "system_head": (system or "")[:80],
                "wallet_before_micro": w, "spent_before_micro": spent, "margin_micro": margin,
            }
            cap = CAP
            try:
                cap = int(open(os.environ["PX_CAP_FILE"]).read().strip())
            except (KeyError, OSError, ValueError):
                pass
            row["cap_micro"] = cap
            if spent is not None and spent + margin > cap:
                row["refused_by_proxy"] = True
                record(row)
                print(f"#{k} REFUSED spent {spent/1e6:.0f} + margin {margin/1e6:.0f} > cap {cap/1e6:.0f}", flush=True)
                return self.send_json(402, {"error": {"message": "insufficient_credit: round cap of the item 374 harness",
                                                       "type": "billing_error", "code": "insufficient_credit"}})
        t0 = time.time()
        conn = upstream()
        try:
            conn.request(method, self.path, body=raw if raw else None, headers=hdr)
            r = conn.getresponse()
        except Exception as e:
            if row is not None:
                row["proxy_error"] = str(e)[:300]
                record(row)
            return self.send_json(502, {"error": {"message": f"proxy upstream error: {e}"}})
        if row is not None:
            row["balance_header_micro"] = r.getheader("x-graphrt-balance")
        self.send_response(r.status)
        for key, value in r.getheaders():
            if key.lower() not in HOP:
                self.send_header(key, value)
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()

        def out(data):
            if data:
                self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
                self.wfile.flush()

        buf = b""
        whole = b""
        first = None
        try:
            while True:
                data = r.read1(65536) if hasattr(r, "read1") else r.read(65536)
                if not data:
                    break
                if first is None:
                    first = time.time() - t0
                out(data)
                if row is not None:
                    whole += data if len(whole) < 4_000_000 else b""
                    buf += data
                    while b"\n" in buf:
                        line, buf = buf.split(b"\n", 1)
                        self.parse_line(line, row)
        finally:
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            conn.close()
        if row is not None:
            if buf:
                self.parse_line(buf, row)
            row["status"] = r.status
            row["latency_ms"] = int((time.time() - t0) * 1000)
            row["first_byte_ms"] = int((first or 0) * 1000)
            if r.status != 200 or not row.get("streamed"):
                try:
                    j = json.loads(whole)
                    if "error" in j:
                        row["error"] = json.dumps(j["error"])[:500]
                    self.take(j, row)
                except Exception:
                    if r.status != 200:
                        row["error"] = whole[:500].decode("utf-8", "replace")
            record(row)
            print(f"#{row['k']} {row['phase']} {row['model']} -> {row.get('served_model')} fb={row.get('fallback')} "
                  f"st={r.status} in={row.get('prompt_tokens')} out={row.get('completion_tokens')} {row['latency_ms']}ms", flush=True)

    def take(self, chunk, row):
        x = chunk.get("x_graphrt")
        if isinstance(x, dict):
            for key in ("tier", "served_model", "served_provider", "priced_model", "fallback", "fallback_reason",
                        "escalated", "cost_micro", "cost_micros", "balance_micro", "request_id"):
                if key in x:
                    row[key] = x[key]
            row["x_graphrt_keys"] = sorted(x.keys())
        u = chunk.get("usage")
        if isinstance(u, dict):
            row["prompt_tokens"] = u.get("prompt_tokens")
            row["completion_tokens"] = u.get("completion_tokens")
            row["total_tokens"] = u.get("total_tokens")
            details = u.get("prompt_tokens_details") or {}
            row["cached_tokens"] = details.get("cached_tokens")
            row["usage_raw"] = u
        for ch in chunk.get("choices") or []:
            if ch.get("finish_reason"):
                row["finish"] = ch["finish_reason"]
        if chunk.get("model"):
            row["answer_model"] = chunk["model"]

    def parse_line(self, line, row):
        line = line.strip()
        if not line.startswith(b"data:"):
            return
        payload = line[5:].strip()
        if payload == b"[DONE]":
            return
        row["streamed"] = True
        try:
            self.take(json.loads(payload), row)
        except Exception:
            pass

    def do_GET(self):
        self.forward("GET")

    def do_POST(self):
        self.forward("POST")


if __name__ == "__main__":
    port = int(os.environ.get("PX_PORT", "18374"))
    print(f"proxy on 127.0.0.1:{port} -> {UP.geturl()} cap {CAP/1e6:.0f} IDR", flush=True)
    ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
