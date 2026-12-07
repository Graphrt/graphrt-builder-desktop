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

## What the router is expected to do (the contract this client was written against)

Base URL: `GRAPHRT_ROUTER_URL` env / the `graphrt_router_url` setting / `https://api.graphrt.com/v1`.
`https://` only (plain `http://` to this computer for tests). Nothing is active without a token: the
`graphrt` key in the credential store (set with the card, or `set_api_key` in Studio).

`POST {base}/chat/completions` (OpenAI format, streaming), model name `graphrt-auto`. Headers:

| Header | Value |
| --- | --- |
| `Authorization` | `Bearer <token>` |
| `x-graphrt-team-id` | the team wallet (`GRAPHRT_ROUTER_TEAM_ID` / `graphrt_router_team_id`); absent = the token's personal wallet |
| `x-graphrt-actor` | the member who pressed the button (Studio wraps the request in `graphrt_credit::with_actor`) |
| `x-graphrt-task-hint` | `tools` when the request has tools, `structured` with a response format, else `text` |
| `x-graphrt-confirm` | `1`, once, after the person confirmed a `confirm_required` |

A refusal is `402` with the code word first in the error message, for example
`{"error":{"code":"insufficient_credit","message":"insufficient_credit: this step needs about Rp 4.000, your balance is Rp 1.200"}}`
(graphrt-llm keeps only `error.message`, so the word must be in it). The message is shown to the person
under the dialog, so it should read well.

`GET {base}/me/wallets` with the bearer token:

```json
{ "wallets": [ { "owner_kind": "user" | "team", "owner_ref": "ws_core", "balance_micro": 12500000000,
                 "low_balance": false, "top_up_url": "https://..." } ] }
```

1 credit = Rp 1 = 1.000.000 micro. With a team id configured the team's wallet is shown, else the user's.

## Not done yet

Pausing a run when the credit ends (`resumable`), a per-run `run_id`/`run_budget` header, and Graphrt
Credit in agents that are put online (needs a token per agent) wait for the router and billing phases.
