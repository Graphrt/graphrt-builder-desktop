# Graphrt Credit

Graphrt Credit lets a person (Desktop) or a team (Graphrt Studio) pay for models with credit from the
Graphrt router instead of an AI key of their own. Own keys, Amazon Bedrock included, stay exactly as
they are and never go through the router.

## What a person sees

- **Connections > AI models**: a "Graphrt Credit" card, first in the list. Paste the Graphrt token and the
  app asks the router for the wallet before it saves anything. The card then shows the balance, a
  **Top up** button and "Use by default".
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
- A published (online) agent cannot use Graphrt Credit yet: the token stays on this computer or server.
  Put it online offers to switch the agent to a connected key.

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
next turn needs: it is returned unchanged (graphrt-llm does). Images are still refused (400
`unsupported_content`).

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
request; the same request goes again with `x-graphrt-confirm: <confirm_token>`. The confirmation is kept per
token **and per member** (the member of the current `with_actor`), so on a team server one person's "yes"
never confirms another member's step. **Gap:** graphrt-llm keeps only `error.message`, and the router's message
does not contain the token, so the app cannot read it. Until the router puts `confirm_token=<token>` in the
message (read by `refusal.rs`) the app sends the older `x-graphrt-confirm: true`, which the router accepts
unless it runs with `ROUTER_CONFIRM_REQUIRE_TOKEN=1`.

### The wallet

`GET {base}/wallet` with the token (and the team header for a team): `{ account_id, personal: Wallet | null,
team: { team_id, role, can_use, can_top_up, wallet: Wallet } | null }`, `Wallet = { available_micro, paid_micro,
trial_micro, held_micro, trial: { status } (personal), low_balance (team) }`. 1 credit = Rp 1 = 1.000.000 micro.
Connecting asks for it (a `401` is a wrong token) before it saves the token. The card shows the team's wallet
when a team id is set, else the person's; a viewer sees the balance but `can_use` is false (no warning, a note
that only operators and owners spend it); the free credit state is passed on. A personal wallet has no low
level of its own: under 2.000 credits counts as low. The router says nowhere to top up: the page is
configured (`GRAPHRT_TOP_UP_URL` / `graphrt_top_up_url`, https) and the button shows when it is set and the
person may top up (`can_top_up`).

## Not done yet

- Reading the balance from the `x-graphrt-balance` header of an answer (graphrt-llm does not hand out headers).
- The `confirm_token` itself (see above), and signing in to collab from the card to get a person's token (today
  it is pasted).
- Pausing a run when the credit ends (`resumable`), a per-run `x-graphrt-run-id`, and Graphrt Credit in agents
  that are put online (needs a token per agent).
