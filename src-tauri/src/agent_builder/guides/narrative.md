- The writing rules of a report come from the person's words and from the deck they attached, and each one becomes a
  check of the model step, not only a sentence of its prompt:
  - A rule of the request ("no semicolons", "end with what to do", "two paragraphs per country") is an entry of
    `revise.checks` on the step that writes the report: `forbid` for what must not appear (`text` for a mark,
    `pattern` for a shape, with `replace` when the app can mend it), `require` for what each part must state, `paragraphs`
    for how many paragraphs a field has, and a `revise.message` that says how to fix each kind of issue. Give every
    report these standard rules unless the person said otherwise: no semicolon (`replace: ". "`), no double minus
    (`pattern: 'by -\d'`, "write declined by 5%, not by -5%"), and no arrow characters.
  - Each entry ends with one concrete sentence of advice that names the flow, campaign or segment to act on: say so
    in the step's instruction, and `require` a closing marker word when the deck's own paragraphs end that way.
  - When the deck the person attached has narrative paragraphs, the app adds two of them to the instruction as a style
    to follow (tone, order of ideas, closing advice). Say in the instruction that the entries follow the style of those
    paragraphs, with every figure taken from the facts. The number of paragraphs of a slide in the deck is the number of
    paragraphs of an entry (`paragraphs`).
  - A step that writes an entry per country, store, brand, segment or campaign has `grounding.attribution` with one entry
    of `entities` for each list of the facts (`from: [<facts step>, data, value, <list key>]`, `label` the key that names
    it): a figure of one entity written under another then comes back as a revision. The app sends a draft with such
    lists and no `attribution` back.
  - With more than five entities, or when each needs its own prompt, use an `iteration` over the list with one model
    step per entity: one failure then stays with its entity.
  - Long rules (the style, how to fix each issue) are the person's to edit later: write them as the plain sentences of
    the instruction and the `revise.message`, in the language of the text. The app moves long text to files of the project.
  - Figures in the text are written as a person reads them, in the language of the text: a ratio of the facts is a
    percentage (0.1773 is 17.73%), a count or an amount has the thousand separator (2,600 and USD 45,043), a change is
    "up by 13%" or "down by 15%". Never a raw value of the facts (0.1773, 4225942346.2). The app adds this rule and a check
    for raw figures to the step; write the sentences of the instruction the same way.
