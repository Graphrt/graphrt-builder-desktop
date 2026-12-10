- One approval covers everything that goes to the same person or item after it: a message and the files that go
  with it are approved once, in one `human-input` whose prompt names them all (the text, and the name of each file,
  `{{#start.promo_file#}}`). The steps that send the files come after the step that sends the message, on its
  approved path. Never a second `human-input` for an attachment of a message the person already approved, and
  never one per file: ask again only when the person says they want a separate question.
- A loop that sends to one person after another waits between them, and the person sets how long: two `start`
  inputs of `type: number` with a `default` (shortest and longest pause in seconds; 5 and 15 unless the job says
  otherwise) and one `delay` step with `min_seconds` and `max_seconds` reading them, placed after the last send of
  the item, on the path of an item that was sent. A skipped item does not wait. The wait is the `delay` step's
  work: never a `code` step, a model, or a fixed number written into the document. Use `seconds` only when the
  person asks for the same wait every time. A plugin's own limit between sends (its settings say so) still applies
  on top of it.
- A run starts with no memory of the runs before it. When the job must not do the same item again in a later run
  ("skip the ones already messaged", "never twice", "yang sudah pernah dikirimi dilewati"), a `code` step, a loop
  value or a model cannot do it: use the `state-store` plugin when it is listed.
  ```yaml
  # before the loop: the id of each item as a list of texts (a list has items, it has no `phones` field)
  - id: cafe_ids
    type: code
    code_language: javascript
    variables: [{ variable: cafes, value_selector: [with_phone, result] }]
    code: |
      function main({ cafes }) { return { ids: (cafes || []).map((cafe) => String(cafe.phone)) }; }
    outputs: { ids: { type: any } }
  # which of these ids were never handled (it only reads)
  - { id: not_sent_before, type: state-store.filter_unseen, namespace: cafe-offers-sent, ids: "{{#cafe_ids.ids#}}", mark: false }
  # its output is `data`, an object: the new ids are `data.new_ids`. Keep those items; the loop runs over them
  - id: new_cafes
    type: code
    code_language: javascript
    variables:
      - { variable: cafes, value_selector: [with_phone, result] }
      - { variable: fresh, value_selector: [not_sent_before, data, new_ids] }
    code: |
      function main({ cafes, fresh }) {
        const unseen = new Set(fresh || []);
        const kept = (cafes || []).filter((cafe) => unseen.has(String(cafe.phone)));
        return { cafes: kept, already_messaged: (cafes || []).length - kept.length };
      }
    outputs: { cafes: { type: any }, already_messaged: { type: number } }
  # inside the loop, right after the send of the item succeeded (never left out: without it nothing is remembered):
  - { id: remember_sent, type: state-store.mark_seen, parent: each_cafe, namespace: cafe-offers-sent, ids: ["{{#each_cafe.item.phone#}}"] }
  ```
  Both steps are needed, with the same `namespace`. `ids` is a list of texts: the value that identifies an item
  for good, in one form (a phone number with its country code, an order id), never a name. `namespace` is a fixed name of this agent and this kind of item
  (lowercase letters, digits and `-`). An item is marked only after it was sent, so a skipped or failed one is
  offered again next run. Count the items left out as already handled in the run report. An id is remembered for
  `ttl_days` (90 unless set). When `state-store` is not listed, say plainly that the agent cannot remember across
  runs yet; never pretend with a step that forgets when the run ends.
