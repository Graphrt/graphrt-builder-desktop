# Graphrt Credit

Graphrt Credit lets a person (Desktop) or a team (Graphrt Studio) pay for models with credit from the
Graphrt router instead of an AI key of their own. Own keys, Amazon Bedrock included, stay exactly as
they are and never go through the router.

Prices are the exception: **Estimate the cost** and the comparison of cheaper models get their prices
from the router, also for an agent on your own key. After you agree, the comparison also sends the AI
answers of the run to the router. See [privacy.md](privacy.md) for what they send.

## What a person sees

- **Connections > AI models**: a "Graphrt Credit" card, first in the list. **Sign in with Graphrt** opens the
  browser (the same sign in as Settings > Team server, asked again only when not signed in), the app asks the
  router for the wallet, and only then turns credit on. The card shows the balance, **Top up**, "Use by
  default" and **Sign out**. Pasting a token (and a router address) is still possible under "Advanced".
- **Sign in ended** (the refresh token was revoked or expired): the card says so in plain words and offers
  **Sign in again**; nothing is sent to the router without a token.
- **Default model**: with Graphrt Credit connected and no default chosen, new agents and the builder use it.
  If the person (the team owner in Studio) chose one of their own keys as the default, that key wins.
  The app never moves from credit to a key, or back, by itself.
- **Low balance**: a banner on Connections and on the New agent screen when the router says the balance is
  low, with Top up.
- **A refused call** (HTTP 402) opens one dialog, whatever started the call:
  - `insufficient_credit`: "your credit is not enough", with **Top up** and **Use my own AI key** (opens
    Connections, changes nothing).
  - `confirm_required`: "this step will use a lot of credit", with **Yes, use the credit** or **Cancel**.
    Yes marks the next request with `x-graphrt-confirm: 1`; the person then repeats the step.
- In the desktop app a published (online) agent cannot use Graphrt Credit: the token stays on this
  computer, and Put it online offers to switch the agent to a connected key. In Graphrt Studio a published
  agent can use it: the team's router token is copied to the online copy.

## What the router does (checked against its published API)

Checked on 2026-12-07 against `docs/router-api.openapi.yaml`, `docs/errors.md` and `docs/tools.md` of
Graphrt/graphrt-router `main` (router #6 and #7) and the billing contract. Router and billing were not deployed
yet: the tests run against a fake router that answers in the documented shapes. No real model is called.

Base URL: `GRAPHRT_ROUTER_URL` env / the `graphrt_router_url` setting / `https://api.graphrt.com/v1`.
`https://` only (plain `http://` to this computer for tests). Nothing is active without a token: the
`graphrt` key in the credential store (set with the card, or `set_api_key` in Studio).

### Who pays

The token decides, and the router checks it (`GET /v1/me` of collab for a person's token):

- A person's own token is their collab access token (`gca1....`). The router takes the account and the roles
  from collab, so the app sends no account and no actor. A team wallet is chosen with `x-graphrt-team`
  (`GRAPHRT_ROUTER_TEAM_ID` / `graphrt_router_team_id`); the router refuses a non member (404 `team_not_found`)
  and a viewer (403 `viewer_cannot_call_models`).
- A service token is for a team server (Studio). The server names whose credit: `x-graphrt-team` with
  `x-graphrt-actor` (the member who pressed the button, set with `graphrt_credit::with_actor`), or
  `x-graphrt-user` (`GRAPHRT_ROUTER_USER_ID` / `graphrt_router_user_id`) for a personal wallet.

### Model requests

`POST {base}/chat/completions` (OpenAI format, streaming), model name `graphrt-auto`. Other headers:
`x-graphrt-task: extract` for a structured (JSON) answer, none otherwise, and `x-graphrt-confirm` (below).
Tool calls are served in full (tools, `tool_choice`, `parallel_tool_calls`, `role: tool`, streamed calls), so
agents and the builder can run on credit. A Gemini call id `gm_<uuid>.<signature>` carries the signature the
next turn needs: it is returned unchanged (graphrt-llm does). Pictures in user messages are accepted
as `image_url` parts since 8 December 2026: PNG, JPEG, GIF or WebP, at most 5 MiB each, 10 per request
and 8 MiB for the whole request (see `docs/images.md` of Graphrt/graphrt-router). Any other content
part, or a picture outside a user message, answers 400 `unsupported_content`. The builder chat still
refuses a picture when its model is `graphrt-auto`, because `chat_files::model_sees_pictures` goes by
the model's name.

### Errors

`error.message` starts with the code word and `": "` (`insufficient_credit: not enough credit for this
request`), and graphrt-llm keeps only the message, so the refusals are recognized by that word
(`graphrt_credit/refusal.rs`), never by the sentence:

| Code word | The person sees |
| --- | --- |
| `insufficient_credit`, `trial_hold_limit_exceeded` | "not enough credit": Top up, or use my own key |
| `member_cap_exceeded` | the team owner's monthly limit for this member is reached: ask an owner (no top up) |
| `confirm_required` | "this step will use a lot of credit": Yes / Cancel |

Every other code word (`billing_unavailable`, `viewer_cannot_call_models`, ...) is shown as the router's own
message.

### Confirming an expensive step

`402 confirm_required` carries a one time `confirm_token`, signed and bound to the wallet, the member and the
request; the same request goes again with `x-graphrt-confirm: <confirm_token>`. The router ends the 402 message
with ` confirm_token=<token>` (graphrt-llm keeps only `error.message`), the app reads the token from there, and
sends it back once the person agrees. The confirmation is kept per token **and per member** (the member of the
current `with_actor`), so on a team server one person's "yes" never confirms another member's step. A message
without a token (an older router) is confirmed with `x-graphrt-confirm: true`, which the router accepts unless
it runs with `ROUTER_CONFIRM_REQUIRE_TOKEN=1`.

**Once per build.** Every call of a build also carries `x-graphrt-run-id` (the same id as `x-graphrt-session`:
one build is one run). The router then remembers a confirmation made with a real token for that wallet, member
and run: the later expensive steps of the same build are not asked again while it lasts (30 minutes and half of
the balance at the confirmation, by default; `docs/errors.md`, "Confirming once per run", in the router). The
answer's `x-graphrt-run-confirmed` header says so; the app does not read it (graphrt-llm hands out no headers) and
needs nothing new: a step that no longer fits gets a `confirm_required` again and the same dialog. Nothing
changes for the bare `true` of an older router, which confirms one step only.

### The wallet

`GET {base}/wallet` with the token (and the team header for a team): `{ account_id, personal: Wallet | null,
team: { team_id, role, can_use, can_top_up, wallet: Wallet } | null }`, `Wallet = { available_micro, paid_micro,
trial_micro, held_micro, trial: { status } (personal), low_balance (team) }`. 1 credit = Rp 1 = 1.000.000 micro.
Connecting asks for it (a `401` is a wrong token) before it saves the token. The card shows the team's wallet
when a team id is set, else the person's; a viewer sees the balance but `can_use` is false (no warning, a note
that only operators and owners spend it); the free credit state is passed on. A personal wallet has no low
level of its own: under 2.000 credits counts as low. The Top up button shows when the person may top
up (`can_top_up`: their own wallet always, a team's only for its owner).

### Signing in (the account token)

A person signs in with their Graphrt (collab) account; the card reuses `crate::collab` (loopback sign in in the
browser, refresh token in the OS keychain under `collab:<server>`, refreshed one request at a time because a
refresh token works once). The router wants the access token (`gca1.`, about 10 minutes), so the `graphrt`
credential entry holds only a marker (`graphrt-account:collab`, not a secret) and `graphrt_credit::account::resolve_token`
asks the account for a fresh token before every model request, balance check and top up. A pasted token is used as
it is. If the sign in ended, `credentials` errors read "Your Graphrt sign in ended. Sign in again…" (never the
team-server wording) and the card offers **Sign in again**. **Sign out** removes the marker (credit off); the
team sign in of Settings stays. The router has to accept tokens of the collab server the app is signed in to
(`collab.graphrt.com` by default); another team server's token is refused with 401.

### Top up

The app keeps no payment address (the old `GRAPHRT_TOP_UP_URL` / `graphrt_top_up_url` are gone). **Top up** asks
the router for a payment session of the wallet in use and opens the page it returns in the browser; while the
page is open the balance is read every 5 seconds (and when the person comes back to the app) until it goes up.
The minimum is Rp 50.000 (the router enforces it too). The contract is final (router #14, billing #16; billing
not deployed yet, production answers 503 `payments_not_configured` until the payment gateway is switched on):

```text
POST {base}/topups   Authorization: Bearer <account token>   Idempotency-Key: <uuid per attempt>
{ "wallet": "personal" | "team", "team_id": "ws_..." (team only), "amount_idr": 50000 }
201 { "topup_id", "status": "pending", "amount_idr", "fee_idr": 0, "total_idr", "expires_at", "payment_url": "https://..." }
```

No `channel_code` is sent, so the answer is one hosted page (Midtrans Snap) where the payer picks the payment
method. The page decides which methods are offered and what they cost, so the app names no method and shows no fee
of its own (`fee_idr` is only read, never promised). Nothing the person sees names the payment gateway, which is the
owner's choice and can change. A named channel's `WEB_URL` action is still accepted if `payment_url` is null.

Errors are `{ "error": { "code", "message", "reason"? } }` and the **status decides the meaning** (`owner_required`
is 403 here but a 400 for a model call without owner headers):

| Status, code word | The person reads |
| --- | --- |
| 400 `invalid_request` (`reason` `amount_too_small`, or none) / `amount_out_of_range` | smaller than Rp 50.000 / more than one top up can be |
| 401 `invalid_token` | the sign in ended, sign in again |
| 403 `owner_required`, 404 `team_not_found` | only a team owner can top up the team credit |
| 409 `idempotency_conflict`, 404 `topup_not_found` | did not start properly, press again (nothing charged) |
| 429 `rate_limit_exceeded`, 503 `payment_gateway_unavailable` + `Retry-After` | try again in N seconds or minutes |
| 503 `billing_unavailable`, `identity_unavailable`, 502 `billing_error` | busy, try again |
| 502 `payment_gateway_rejected` | the payment service could not create it, nothing charged |
| 503 `payments_not_configured`, 404/405/501 with no code word | not available in the app yet, nothing charged |

Anything else stays a short error ("answered 500"), never the router's text. The app opens only an `https://` page
without credentials in it.

## Not done yet

- Reading the balance from the `x-graphrt-balance` header of an answer (graphrt-llm does not hand out headers).
- Pausing a run when the credit ends (`resumable`), and Graphrt Credit in agents
  put online from the desktop app (needs a token per agent).
