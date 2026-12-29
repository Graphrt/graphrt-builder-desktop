# graphrt workflow format (desktop cheat-sheet)

Reply with ONE YAML document. Shape:

```yaml
version: "1"
name: short-kebab-name
description: One sentence.
env:                                   # read as {{#env.NAME#}}
  - { name: API_TOKEN, type: secret }  # a credential the user supplies (kept in the keychain)
  - { name: SHOP_URL, type: string, value: "https://shop.test" }  # a setting, with its value
graph:
  nodes: [ ... ]
  edges: [ ... ]
```

## Rules
- Node `id`: unique, no spaces, no dots; not `sys`, `env` or `conversation`.
- Every node has `id`, `type`, optional `title` (short, plain words, shown to the user).
- Exactly one `start` node. Every node must be reachable from it via edges.
- Values: template `"Hi {{#start.name#}}"` (paths walk keys/indexes: `{{#fetch.json.items.0.name#}}`)
  or selector `[node_id, output, key]`. Only reference node ids that exist.
- Booleans are only `true` / `false`.

## Edges
```yaml
- { source: a, target: b }                       # normal
- { source: review, target: send, handle: send } # branch: handle = action id / case id / class id
- { source: check, target: other, handle: "false" }  # if-else when no case matches
```
Edges never cross into or out of an iteration/loop body.

## Nodes

`start` - run inputs, output under `start`:
```yaml
variables:
  - { variable: area, type: text-input, required: true, label: Area to search }
  # types: text-input, paragraph, select (+ options), number, checkbox, json,
  #   file (one file the person picks each run), file-list (several files)
  - { variable: sales, type: file, required: true, label: Sales spreadsheet }
```

`end` - run outputs:
```yaml
outputs: [{ variable: summary, value_selector: [writer, text] }]
```

`answer` - message to the user: `answer: "Done: {{#writer.text#}}"`

`llm` - ask a model. Outputs `text` (and `structured_output` when enabled):
```yaml
model: { provider: openai, name: gpt-5.4-mini, completion_params: { temperature: 0.2 } }
prompt_template:
  - { role: system, text: "You are ..." }
  - { role: user, text: "{{#start.question#}}" }
structured_output_enabled: true          # optional
structured_output: { schema: { type: object, properties: { score: { type: number } } } }
```
Providers: `openai`, `anthropic`, `gemini`, `ollama`.
Optional checks of the answer (outputs `grounded`, `unsupported`, `revisions`, `issues`):
```yaml
grounding:                               # every number must be one of the facts
  facts: [[numbers, data, value]]
  check: numbers
  numbers: { tolerance: rounding, ratios_as_percent: true }
  attribution: { entities: [{ from: [numbers, data, value, stores], label: store }] }  # optional
  on_fail: output                        # or error
revise: { max_rounds: 2, checks: { forbid: [{ text: ";", message: "use a full stop" }] } }  # ask again
```

`agent` - model with tool loop, only when the order of the work is not known in advance (see the rules). Outputs `text`:
```yaml
model: { provider: anthropic, name: claude-sonnet-5-6 }
instruction: "You are ..."
query: "{{#start.request#}}"
max_iterations: 6                        # at most 8
max_tool_calls_per_turn: 4               # at most 4
tools: [crm/search_contacts, crm/update_contact]  # each tool by name; or agents/<agent id> (a team)
require_approval: [crm/update_contact]   # every tool that sends, pays or changes; ["*"] asks before each call
pii_guard: block                         # warn for customer records or a chatbot customer
```

`tool` - run another of the user's agents (tool = agent id); outputs `text`, `json` (its outputs):
```yaml
{ provider_id: agents, tool_name: <agent id>, timeout_ms: 600000, tool_parameters: { place: { type: variable, value: [find, json, first] } } }
```

`question-classifier` (branch) - outputs `class_id`; edges use the class id as handle:
```yaml
model: { provider: openai, name: gpt-5.4-mini }
query_variable_selector: [start, message]
classes: [{ id: billing, name: Billing questions }, { id: other, name: Anything else }]
```

`parameter-extractor` - outputs each parameter:
```yaml
model: { provider: openai, name: gpt-5.4-mini }
query: [start, message]
parameters: [{ name: city, type: string, description: Destination city, required: true }]
```

`http-request` - outputs `status_code`, `body`, `text` (readable text, a page without markup), `headers`, `json`:
```yaml
method: post                             # get | post | put | patch | delete
url: "https://api.example.com/items"
headers: "Accept: application/json"
params: [{ key: q, value: "{{#start.query#}}" }]
authorization: { type: api-key, config: { type: bearer, api_key: "{{#env.API_TOKEN#}}" } }
body: { type: json, data: '{"name": "{{#start.name#}}"}' }   # none | json | raw-text | form-data
timeout: { connect: 5, read: 30 }
```

`human-input` (branch, pauses until the user answers). Outputs `action` and field values;
edges use the action id as handle; `outcome: approve|reject` on each yes/no button, none on a plain choice:
```yaml
prompt: "Send this message to {{#each.item.name#}}? You can change it first."
form: { fields: [{ name: message, label: Message, type: paragraph, required: false, default: "{{#draft.text#}}" }] }
actions: [{ id: send, title: Send, outcome: approve }, { id: skip, title: Skip, outcome: reject }]
```
A field with a `default` shows that text ready to change (types: text, paragraph, number, checkbox);
the next step reads what the person left there, `{{#review.message#}}`, not the draft. Keep such a
field `required: false`: a required field must be filled in for every button, Skip included.
Optional time limit: `expire_after_ms: 7200000` expires the question after 2 hours, then
`on_expire: { action: skip }` answers with that button (field defaults) or
`on_expire: stop` (default) stops the run. Omit `expire_after_ms` to wait until answered.
(A node's `timeout_ms` is its per-attempt timeout, not the question's time limit.)

`if-else` (branch) - first matching `case_id`, else handle `false`:
```yaml
cases:
  - case_id: big
    logical_operator: and
    conditions: [{ variable_selector: [start, amount], comparison_operator: ">", value: "100" }]
```
Operators: contains, not contains, is, is not, empty, not empty, =, ≠, >, <, ≥, ≤.

`template-transform` - Jinja2; output `output`:
```yaml
template: "{% for c in cafes %}- {{ c.name }}\n{% endfor %}"
variables: [{ variable: cafes, value_selector: [find, json, results] }]
```

`text-check` - checks the text of values; outputs `passed`, `issues`, `notes`, `fixed`:
```yaml
text: [numbers, data]                    # a selector or a list of selectors
forbid: [{ detect: email }, { detect: phone }, { text: "Spring Sale", message: "the sale ended" }]
require: [{ field: summary, text: "12.5%" }]   # optional; also `pattern`, `paragraphs: { highlights: 2 }`
on_fail: error                           # stop the run on an issue; or output
```

<!-- rule-check -->
<!-- fact-set -->
`code` - a small JavaScript function for what must be exact: bounding or rounding a number, counting,
reshaping a list, cleaning a phone number. No network, no files. Outputs are what `main` returns:
```yaml
code_language: javascript
variables: [{ variable: asked, value_selector: [start, max_items] }]
code: |
  function main({ asked }) {
    return { count: Math.min(20, Math.max(1, Math.round(Number(asked) || 10))) };
  }
outputs: { count: { type: number } }       # types: string, number, boolean, any (a list or an object)
```

`delay` - waits before the next step (a pause between the messages of a loop); outputs `waited_seconds`.
A new random pick between the two each time it runs (numbers or templates), or `seconds: 10` for a fixed wait:
`{ id: pause, type: delay, min_seconds: "{{#start.shortest_pause#}}", max_seconds: "{{#start.longest_pause#}}" }`

`list-operator` - outputs `result`, `first_record`:
```yaml
variable: [find, json, results]
filter_by: { enabled: true, conditions: [{ key: rating, comparison_operator: ">", value: "4" }] }
limit: { enabled: true, size: 10 }
```

`knowledge-retrieval` - search knowledge bases; output `result` (list of `{content, title, score}`):
`query_variable_selector: [start, question]`, `dataset_ids: [kb_...]`, `multiple_retrieval_config: { top_k: 4 }`.
Feed an `llm` with `context: { enabled: true, variable_selector: [look_up, result] }` and `{{#context#}}`.

`variable-aggregator` - first non-null: `variables: [[branch_a, text], [branch_b, text]]`

`iteration` (container) - runs its body once per item; output `output` (list):
```yaml
- { id: each, type: iteration, iterator_selector: [find, json, results],
    output_selector: [send, status_code], is_parallel: false }
- { id: each_start, type: iteration-start, parent: each }   # required body entry
- { id: draft, type: llm, parent: each, ... }               # reads {{#each.item.name#}}, {{#each.index#}}
```
Body edges start at the `iteration-start` node: `{ source: each_start, target: draft }`.
Use `is_parallel: false` when the body contains `human-input`. With
`error_handle_mode: continue-on-error` an item whose step fails gives `null` and the rest go on.
`{{#each.item#}}` is the whole item, with every field it has.

`loop` (container) - repeats its body; body entry is `type: loop-start`:
```yaml
loop_count: 5
loop_variables: [{ label: draft, var_type: string, value_type: constant, value: "" }]
break_conditions: [{ variable_selector: [refine, draft], comparison_operator: contains, value: DONE }]
```

## Per-node options (any node)
`retry: { max_retries: 2, interval_ms: 1000, backoff: 2.0 }`, `timeout_ms: 30000`,
`on_error: { strategy: fail-branch }` (then an edge with `handle: fail-branch`).
