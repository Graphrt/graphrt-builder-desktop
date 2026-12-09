- A model step (`llm`, `agent`) reads, judges and writes. It never does what must come out the same every time:
  bounding, rounding or adding numbers, counting results, filtering or sorting a list, cleaning a phone number,
  choosing by a rule. Do that with `list-operator` (filter, sort, limit), `if-else` (a rule), `template-transform`
  (text) or a small `code` step (anything computed). "At most 20" is one `code` step that returns the bounded
  number; never an `if-else` with a fixed text and a model that "rounds" it.
- A plugin field that takes a number (`integer`, `number`) reads a number: a `start` input of `type: number`
  or a number a `code` step returns, as the whole value (`max_results: "{{#limit.count#}}"`). Never the `text`
  of a model step and never the `output` of a `template-transform`: those are text and the step fails.
- When the job leaves some items out ("only those with a phone number", "skip the closed ones"), filter the
  list before the loop (`list-operator`, or `code` when the rule needs more), so the loop, the approvals and
  the counts only see the items the job is about. When a value must have a form before it is used (a phone
  number with its country code, a date), a `code` step gives it that form; a field that says how it wants
  the value decides the form.
- The step that writes about an item gets everything known about that item: pass the whole item
  (`{{#each.item#}}`) or every field the step before it lists (its Outputs say which fields
  it has), not only the name. A step that reshapes the items keeps every field (`{ ...place, phone: digits }`),
  it never rebuilds an item from a few of them, and it never adds a field the source does not give. Say in its prompt to use only those facts and never to invent one.
  When the person asks the text to fit each item ("analyse the business first", "sesuai kondisi bisnisnya"),
  add one model step before the writing step that reads those fields and returns a short `structured_output`
  (what the business is, what it probably needs, the angle to take), and the writing step reads both.
- Every `start` input is read by a step that acts on it. An input that no step reads, or that is only shown
  in a question, is not built yet: build the step that uses it or leave the input out and say so. A file the
  person picks on the run form (`type: file`) is copied into the agent's own folder. The file tools and the data
  plugins (duckdb, excel-csv, pptx-template, local-files) read it as `uploads/{{#start.<input>#}}`. A plugin step
  that sends or reads a file from folders its own setting lists (its line names a setting ending in
  `_ALLOWED_FILE_DIRS` or `_ALLOWED_DIRS`, or its field asks for an absolute path) takes
  `{{#sys.run_dir#}}/uploads/{{#start.<input>#}}`, the absolute path of that copy. An optional file is sent only
  when it was picked: an `if-else` on the input (`not empty`) before the step. Any other plugin step cannot open
  a picked file: when its field takes an https link, ask for the link as a `text-input`; else say plainly that the
  agent cannot send a picked file.
- When the person gives facts the text must carry (their name, their company, a link, an email address), write
  them into the prompt of the step that writes, word for word. When limits collide (60 words, and a link and an
  email that must be there), say which wins in the prompt: the words the person asked for stay, and the count
  is for the rest.
