// Tests of the front Worker with a fake fetch (node:test, kept out of Vitest by the file name):
//   node --test deploy/studio/cloudflare/test/*.nodetest.js
import assert from "node:assert/strict";
import { createHmac } from "node:crypto";
import { afterEach, test } from "node:test";

import worker from "../src/index.js";

const env = {
  TEAM: "insignia",
  ORIGIN_HOST: "insignia-studio-origin.graphrt.com",
  PUBLIC_HOST: "insignia.studio.graphrt.com",
  WAKER_URL: "https://waker.example/",
  WAKER_HMAC: "test-secret",
};

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});

/**
 * Installs a fake fetch. `origin` answers requests to the origin host, the waker
 * answers {"woke": true}. Returns the list of calls.
 * @param {(url: URL, init: RequestInit | undefined) => Response | Promise<Response>} origin
 */
function fakeFetch(origin) {
  /** @type {{url: URL, init: RequestInit | undefined}[]} */
  const calls = [];
  globalThis.fetch = async (input, init) => {
    const url = new URL(typeof input === "string" ? input : input.url);
    calls.push({ url, init });
    if (url.href === env.WAKER_URL) {
      return Response.json({ team: "insignia", woke: true });
    }
    return origin(url, init);
  };
  return calls;
}

function context() {
  /** @type {Promise<unknown>[]} */
  const pending = [];
  return { pending, ctx: { waitUntil: (/** @type {Promise<unknown>} */ p) => pending.push(p) } };
}

const studioAnswer = (body = "ok", init = {}) =>
  new Response(body, { status: 200, ...init, headers: { "x-studio": "1", ...(init.headers || {}) } });

test("a page load while the editor sleeps shows the starting page and wakes it, signed", async () => {
  const calls = fakeFetch(() => {
    throw new TypeError("connection refused");
  });
  const { pending, ctx } = context();
  const response = await worker.fetch(
    new Request("https://insignia.studio.graphrt.com/", { headers: { "Sec-Fetch-Mode": "navigate" } }),
    env,
    ctx,
  );
  await Promise.all(pending);
  assert.equal(response.status, 503);
  assert.match(await response.text(), /Starting your Studio/);
  const wake = calls.find((c) => c.url.href === env.WAKER_URL);
  assert.ok(wake, "waker called");
  const body = String(wake.init?.body);
  const headers = new Headers(wake.init?.headers);
  const expected = createHmac("sha256", env.WAKER_HMAC).update(body).digest("hex");
  assert.equal(headers.get("x-studio-signature"), expected);
  assert.deepEqual(
    { team: JSON.parse(body).team, action: JSON.parse(body).action },
    { team: "insignia", action: "wake" },
  );
});

test("an API call while the editor sleeps gets 503 studio_waking", async () => {
  fakeFetch(() => new Response("cloudflare 522", { status: 522 }));
  const { pending, ctx } = context();
  const response = await worker.fetch(
    new Request("https://insignia.studio.graphrt.com/rpc/list_projects", { method: "POST", body: "{}" }),
    env,
    ctx,
  );
  await Promise.all(pending);
  assert.equal(response.status, 503);
  assert.equal((await response.json()).code, "studio_waking");
});

test("the editor's own 503 passes through untouched", async () => {
  fakeFetch(() => new Response("opening", { status: 503, headers: { "x-studio": "1" } }));
  const { ctx } = context();
  const response = await worker.fetch(
    new Request("https://insignia.studio.graphrt.com/rpc/x", { method: "POST", body: "{}" }),
    env,
    ctx,
  );
  assert.equal(response.status, 503);
  assert.equal(await response.text(), "opening");
});

test("a running editor gets the request with the public host and its redirects are rewritten", async () => {
  const calls = fakeFetch((url) => {
    if (url.pathname === "/readyz") return studioAnswer();
    return studioAnswer(null, {
      status: 302,
      headers: { Location: `https://${env.ORIGIN_HOST}/auth/done` },
    });
  });
  const { ctx } = context();
  const response = await worker.fetch(
    new Request("https://insignia.studio.graphrt.com/auth/callback?code=1", {
      headers: { "Sec-Fetch-Mode": "navigate" },
    }),
    env,
    ctx,
  );
  assert.equal(response.status, 302);
  assert.equal(response.headers.get("Location"), `https://${env.PUBLIC_HOST}/auth/done`);
  const forwarded = calls.find((c) => c.url.pathname === "/auth/callback");
  assert.ok(forwarded);
  assert.equal(forwarded.url.host, env.ORIGIN_HOST);
  assert.equal(forwarded.url.search, "?code=1");
  assert.equal(new Headers(forwarded.init?.headers).get("X-Forwarded-Host"), env.PUBLIC_HOST);
});

test("/__studio/status reports ready without waking", async () => {
  const calls = fakeFetch(() => studioAnswer());
  const { ctx } = context();
  const response = await worker.fetch(new Request("https://insignia.studio.graphrt.com/__studio/status"), env, ctx);
  assert.deepEqual(await response.json(), { ready: true, service: null });
  assert.equal(calls.filter((c) => c.url.href === env.WAKER_URL).length, 0);
});
