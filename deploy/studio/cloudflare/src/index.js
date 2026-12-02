// Graphrt Studio front Worker: the Custom Domain <team>.studio.graphrt.com.
//
// Every request is passed to the team's origin (<team>-studio-origin.graphrt.com, a proxied
// record the editor task points at itself when it starts) with WebSockets and SSE streamed
// through. When the editor sleeps the origin record is parked and the fetch fails: the
// Worker asks the hub waker to start the editor and answers with a "starting" page (for a
// page load) or a 503 `studio_waking` error (for API calls). The page polls
// /__studio/status until the editor is ready and then reloads.
//
// Environment: TEAM, ORIGIN_HOST, PUBLIC_HOST, WAKER_URL (vars), WAKER_HMAC (secret).

const PROBE_TIMEOUT_MS = 3000;
const WAKE_TIMEOUT_MS = 5000;
// Cloudflare's own "origin unreachable" answers: the editor is asleep or still starting.
const ORIGIN_DOWN = new Set([502, 503, 504, 520, 521, 522, 523, 524, 525, 526, 530]);

export default {
  /**
   * @param {Request} request
   * @param {{TEAM: string, ORIGIN_HOST: string, PUBLIC_HOST: string, WAKER_URL: string, WAKER_HMAC: string}} env
   * @param {{waitUntil(promise: Promise<unknown>): void}} ctx
   */
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    if (url.pathname === "/__studio/status") {
      return status(env);
    }
    if (url.pathname.startsWith("/__studio/")) {
      return new Response("not found", { status: 404 });
    }

    // A page load first checks that the editor answers, so the first visitor after a
    // sleep sees the starting page in about three seconds instead of waiting for
    // Cloudflare's connect timeout.
    if (isPageLoad(request) && !(await ready(env))) {
      ctx.waitUntil(wake(env, "wake"));
      return startingPage(env);
    }

    let response;
    try {
      response = await forward(request, url, env);
    } catch (error) {
      console.log(JSON.stringify({ event: "origin_error", message: String(error) }));
      response = null;
    }
    if (response === null || (ORIGIN_DOWN.has(response.status) && fromCloudflare(response))) {
      ctx.waitUntil(wake(env, "wake"));
      return isPageLoad(request) ? startingPage(env) : wakingError();
    }
    return response;
  },
};

/** @param {Request} request */
function isPageLoad(request) {
  if (request.method !== "GET") return false;
  if (request.headers.get("Upgrade")) return false;
  const mode = request.headers.get("Sec-Fetch-Mode");
  if (mode) return mode === "navigate";
  return (request.headers.get("Accept") || "").includes("text/html");
}

/**
 * Cloudflare's error pages carry no header from our server; the editor's own 502/503
 * answers (for example "still opening the database") carry `x-studio`.
 * @param {Response} response
 */
function fromCloudflare(response) {
  return !response.headers.has("x-studio");
}

/**
 * @param {Request} request
 * @param {URL} url
 * @param {{ORIGIN_HOST: string, PUBLIC_HOST: string}} env
 */
async function forward(request, url, env) {
  const target = new URL(url.pathname + url.search, `https://${env.ORIGIN_HOST}`);
  const headers = new Headers(request.headers);
  headers.set("X-Forwarded-Host", env.PUBLIC_HOST);
  headers.set("X-Forwarded-Proto", "https");
  const response = await fetch(target.toString(), {
    method: request.method,
    headers,
    body: request.body,
    redirect: "manual",
  });
  // Never send the browser to the origin name.
  const location = response.headers.get("Location");
  if (location && location.includes(env.ORIGIN_HOST)) {
    const rewritten = new Response(response.body, response);
    rewritten.headers.set("Location", location.split(env.ORIGIN_HOST).join(env.PUBLIC_HOST));
    return rewritten;
  }
  return response;
}

/** @param {{ORIGIN_HOST: string}} env */
async function ready(env) {
  try {
    const response = await fetch(`https://${env.ORIGIN_HOST}/readyz`, {
      signal: AbortSignal.timeout(PROBE_TIMEOUT_MS),
      headers: { "Cache-Control": "no-store" },
    });
    return response.status === 200 && !fromCloudflare(response);
  } catch {
    return false;
  }
}

/** @param {{TEAM: string, ORIGIN_HOST: string, WAKER_URL: string, WAKER_HMAC: string}} env */
async function status(env) {
  const isReady = await ready(env);
  let service = null;
  if (!isReady) {
    service = await wake(env, "wake");
  }
  return new Response(JSON.stringify({ ready: isReady, service }), {
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

/**
 * Asks the hub waker to start the editor (idempotent: many callers give one task).
 * @param {{TEAM: string, WAKER_URL: string, WAKER_HMAC: string}} env
 * @param {"wake" | "status"} action
 */
async function wake(env, action) {
  const body = JSON.stringify({ team: env.TEAM, action, ts: Math.floor(Date.now() / 1000) });
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(env.WAKER_HMAC),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const signature = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(body));
  const hex = [...new Uint8Array(signature)].map((b) => b.toString(16).padStart(2, "0")).join("");
  try {
    const response = await fetch(env.WAKER_URL, {
      method: "POST",
      headers: { "content-type": "application/json", "x-studio-signature": hex },
      body,
      signal: AbortSignal.timeout(WAKE_TIMEOUT_MS),
    });
    const answer = await response.json();
    console.log(JSON.stringify({ event: "wake", status: response.status, answer }));
    return answer;
  } catch (error) {
    console.log(JSON.stringify({ event: "wake_failed", message: String(error) }));
    return null;
  }
}

function wakingError() {
  return new Response(
    JSON.stringify({
      code: "studio_waking",
      message: "Studio is starting. Try again in about 30 seconds.",
      details: null,
    }),
    {
      status: 503,
      headers: { "content-type": "application/json", "retry-after": "5", "cache-control": "no-store" },
    },
  );
}

/** @param {{TEAM: string}} env */
function startingPage(env) {
  const team = env.TEAM.replace(/[^a-z0-9-]/g, "");
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Starting Graphrt Studio</title>
<style>
  :root { color-scheme: light dark; --bg: #f7f7f5; --fg: #1b1b1a; --muted: #6b6b66; --accent: #3b5bdb; }
  @media (prefers-color-scheme: dark) { :root { --bg: #141413; --fg: #ececea; --muted: #9a9a94; --accent: #748ffc; } }
  * { box-sizing: border-box; }
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 16px;
         background: var(--bg); color: var(--fg);
         font: 16px/1.5 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
  main { max-width: 420px; text-align: center; }
  h1 { font-size: 20px; font-weight: 600; margin: 20px 0 8px; }
  p { margin: 0 0 6px; color: var(--muted); }
  .spinner { width: 36px; height: 36px; margin: 0 auto; border-radius: 50%;
             border: 3px solid color-mix(in srgb, var(--accent) 25%, transparent);
             border-top-color: var(--accent); animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  #slow { display: none; margin-top: 16px; }
</style>
</head>
<body>
<main>
  <div class="spinner" aria-hidden="true"></div>
  <h1>Starting your Studio</h1>
  <p>The ${team} editor was asleep to save costs. This takes about 30 seconds.</p>
  <p>Studio ${team} sedang dinyalakan, tunggu sekitar 30 detik.</p>
  <p id="slow">Still starting. This page reloads by itself when the editor is ready.</p>
</main>
<script>
  const started = Date.now();
  async function check() {
    try {
      const response = await fetch("/__studio/status", { cache: "no-store" });
      const answer = await response.json();
      if (answer.ready) { location.reload(); return; }
    } catch (error) { /* keep polling */ }
    if (Date.now() - started > 60000) document.getElementById("slow").style.display = "block";
    setTimeout(check, 3000);
  }
  setTimeout(check, 3000);
</script>
</body>
</html>`;
  return new Response(html, {
    status: 503,
    headers: { "content-type": "text/html; charset=utf-8", "retry-after": "5", "cache-control": "no-store" },
  });
}
