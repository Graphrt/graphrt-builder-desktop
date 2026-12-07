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

Checked on 2026-12-07 against `docs/router-api.openapi.yaml` and the source of Graphrt/graphrt-router
`main` (phases 3 and 4), and the billing HTTP layer in Graphrt/graphrt-billing.

Base URL: `GRAPHRT_ROUTER_URL` env / the `graphrt_router_url` setting / `https://api.graphrt.com/v1`.
`https://` only (plain `http://` to this computer for tests). Nothing is active without a token: the
`graphrt` key in the credential store (set with the card, or `set_api_key` in Studio).

`POST {base}/chat/completions` (OpenAI format, streaming), model name `graphrt-auto`. Headers:

| Header | Value |
| --- | --- |
| `Authorization` | `Bearer <token>` |
| `x-graphrt-team` | the team wallet (`GRAPHRT_ROUTER_TEAM_ID` / `graphrt_router_team_id`). Needs `x-graphrt-actor`, else `400 actor_required` |
| `x-graphrt-actor` | the member who pressed the button (Studio wraps the request in `graphrt_credit::with_actor`) |
| `x-graphrt-user` | the account of the personal wallet (`GRAPHRT_ROUTER_USER_ID` / `graphrt_router_user_id`), sent only when no team is set. The router refuses a request with neither a team nor a user (`400`) |
| `x-graphrt-task` | `extract` for a structured (JSON) answer; none otherwise. The router reads it only for `graphrt-auto` |
| `x-graphrt-confirm` | `true`, once, after the person confirmed a `confirm_required` |

A refusal is `402` with `{"error": {"message", "type": "billing_error", "code", ...}}`, `code` being
`insufficient_credit` (also `resumable`, `requested_micro`, `available_micro`), `trial_hold_limit_exceeded`
(the per request limit of the free credit) or `confirm_required` (`estimate_micro`, `balance_micro`,
`threshold_pct`). graphrt-llm keeps only `error.message`, and the router's message does not repeat the code
(`not enough credit for this request`, `... send it again with x-graphrt-confirm: true to go ahead`), so the
client recognizes the router's fixed sentences as well as the code words (`graphrt_credit/refusal.rs`).
The message is shown to the person under the dialog.

A successful answer carries `x-graphrt-balance` (micro credits) when a meter charges. graphrt-llm does not
hand response headers to the app, so the app does not read it yet.

**There is no wallet call.** The router serves `POST /v1/chat/completions` and `GET /healthz` only; the
billing service has `GET /v1/wallets/{id}/balance`, but for the router's service token. So:

- Connecting checks the token with an empty chat request (`401` = wrong token, `400 invalid_body` = good
  token; no model call, nothing charged), then saves it.
- The balance is read from `GET {base}/me/wallets` (`{ "wallets": [ { "owner_kind", "owner_ref",
  "balance_micro", "low_balance", "top_up_url" } ] }`, 1 credit = Rp 1 = 1.000.000 micro) **when a router or
  accounts service serves it**. A `404` means "no balance to show": the card says the balance is not
  available, there is no low-credit banner and no Top up button (the page comes with the wallet answer).

## Not done yet

- **Tool calls.** The router answers `400 unsupported_feature` ("tool calling is not supported yet") to a
  request with tools, and images and `tool` messages too. Agents and the builder use tools, so with credit
  as the default model they fail on this router until it serves tools.
- A balance, a low-credit warning and a top up page from the real router (needs a wallet call or reading
  `x-graphrt-balance`).
- A personal wallet needs an account id (`x-graphrt-user`): the router trusts the owner headers of its
  service token, so a person's own Desktop token awaits accounts (router/billing phase 8).
- Pausing a run when the credit ends (`resumable`), a per-run `x-graphrt-run-id`, and Graphrt Credit in
  agents that are put online (needs a token per agent).
