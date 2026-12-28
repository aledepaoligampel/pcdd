---
name: pcdd-specs
description: Keep the living specs of a PCDD project, one file per module with the business rules in force. Use it to record a rule that a change adds, changes, or removes, and to build or refresh a module's spec from its earlier changes and the current code.
---

# PCDD Specs

Follow `.pcdd/core.md`; read it if you have not. A living spec says what holds today in one module, so nobody has to read its past changes to know. It is optional: a project without `pcdd/specs/` works the same.

## The file

`pcdd/specs/<module>.md`, in the project's language. Keep these headings and the rule syntax, which the CLI reads:

```markdown
# stock

## Rules

- R1 (stock S2) Stock never goes below zero in a warehouse.
  Why: a negative balance hides a counting error. Tests: `tests/stock.test.ts`.

## Removed

- R3 (transfers S4) Transfers needed two approvals.

## Unconfirmed

- Does a reverted adjustment keep its number?
```

- A rule is one line: its ID, in parentheses the change and spec it comes from, and a statement that someone can verify. Indented below, the reason and where it is tested; an example only when the statement alone is ambiguous.
- The origin can also be a decision in the Log of a change (`stock L2`), or several origins; a request in a few words goes last. `Why:` and `Tests:` may be written in the project's language; when nothing protects a rule, say so there.
- Only business rules: money, stock, permissions, data, contracts with others. No screens, styling, or how the code is organized.
- IDs are never reused. A rule that stops holding moves to `Removed`, with the change that retired it. A rule that changes keeps its ID: rewrite its statement and add the new origin (`stock S2, transfers S1`); do not retire it to open another.
- `pcdd specs` checks the structure and warns above 150 lines: split the module or prune it. It does not judge the content; that stays with you.

## When you read a spec

A living spec says what is expected; it does not prove what the code does today. Use it to learn the rules without opening old changes. Before a decision of your change depends on a rule, confirm that rule in the code or in its test. If the code contradicts it, that is a suspected defect, as in the core: say which rule, what it states, and what you observed. Do not repeat the rule as a fact, and do not quietly edit the spec to match the code.

## When a change touches a rule

Work small enough to go without a change document can still change a rule. Then update the living spec in the same commit and give the request in a few words as the origin: `- R8 (prices S2, request: decimal comma in the export) ...`. That alone does not call for a change document; the risk level and its review apply as always.

When the work has a change document, each spec says which rule it touches: `stock R3, changes`, `stock, new`, or `stock R5, removes`. When the task that implements it is finished, update the living spec in the same commit and run `pcdd specs`. If the module has no living spec yet, do not create one for this alone; offer the user to build it.

## Build or refresh a module from what exists

Only when the user asks, one module at a time. Never rewrite earlier change documents: they hold what was asked and approved.

1. Read the module's change documents in order, oldest first, and list each behavior that their specs state. A later change overrides an earlier one.
2. Check every candidate against the current code and tests, and use the behavior when that is cheap. Write each rule from what you saw the code do, as a result someone can observe; do not copy the approved wording. A phrase about how it is done, such as "in a single statement", is a claim too: keep it only if the code does exactly that. What the code confirms becomes a rule, with the test that protects it if one exists. What a change retired on purpose goes to `Removed`, or is left out if the spec never had it. What the code does not do although no change retired it is a suspected defect: see step 3.
3. What you cannot confirm goes under `Unconfirmed` as a question; never state it as a new rule. A rule that the spec already has stays in `Rules` with its ID, because earlier changes name it, and the question names it: `- Does R4 still hold for returns?`. If the code reaches the approved result another way, state the result. If the result itself differs from an approved spec, that is a suspected defect: report it, and do not write the code's behavior as the rule.
4. Run `pcdd specs`. Show the user the rules, what you left out and why, and the open questions. The spec is in force once they accept it.
