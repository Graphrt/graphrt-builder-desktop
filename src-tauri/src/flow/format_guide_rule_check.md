`rule-check` - checks named values against rules; outputs `flags`, `passed`, `errors`, `warnings`, `notes`:
```yaml
values: { facts: [numbers, data, value] }
rules:
  - { id: missed, for_each: facts.stores, when: "item.attainment is number and item.attainment < 0.8",
      severity: warning, section: "{{ item.store }}", message: "{{ item.store }} missed its target" }
on_fail: output                          # or error (an `error` flag stops the run)
```
`when`/`for_each` are Jinja2 expressions, `message`/`section` Jinja2 templates; severity error | warning | info.
