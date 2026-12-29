---
name: pcdd-review
description: Independently review a medium- or high-risk PCDD change before committing, with one focused reviewer for medium risk and code review plus verification for high risk. Also supports explicit review requests without authorizing external writes.
---

# PCDD Review

A review needs a fresh agent that did not write the change. If none is available, report it, mark the task blocked (`!`) in the change document as pending review, and stop the commit; do not simulate it yourself. A passing gate does not replace the review. Work without a change document records it in `pcdd/reviews.md` instead, one line each: `- [!] medium, item 2: what changed`. `pcdd status` lists those lines until the review closes and you mark them `[x]`.

## Launch

Launch when the focused tests of the change pass and you do not intend to edit it further. In the same step start `pcdd gate`, and write the evidence in the change document while you wait. Do not touch code or tests until the review returns. If the gate then fails, fix it and treat the fix like any other fix below.

Give the reviewer the relevant specs, the risk, the diff including new files, how to run the project, and the checks already passed. Leave out your reasoning, the Log, and your conclusions.

- **Medium: one reviewer**, with the focused assignment. If the client offers the `pcdd-reviewer` agent, use it without choosing another model: the project set its model.
- **High: two reviewers in parallel**, one for the code and one with the focused assignment applied to every spec in scope. Use the client's native code review if it has one. Never use `pcdd-reviewer` for high risk.

## Focused assignment

Include this in the reviewer's prompt:

- Find how this change could give someone a wrong, misleading, or unusable result. From the diff, choose the few most plausible and serious failures, at most six, and try to reproduce them by running the change. Write the probes together and run them in few steps. Stop when those are answered.
- If the change stores something, find everything in the project that clears, replaces, or expires it, and check what is left afterwards.
- Use the result as its real consumer would, with that consumer's tools and settings, not only through the code that produced it. Include data that already exists and combinations that the implementer did not test.
- Do not repeat checks that passed, modify existing files or user data, use the network, or write to Git. Put probes in a temporary or Git-ignored folder when they work there, so they do not disturb the gate, and delete them at the end.
- When reading the code makes you suspect a failure that can be provoked here, including the failure of an external service, provoke it. "Not verified" is only for what cannot be run here.
- Return `PASS` or `CHANGES`: only defects that you reproduced and that affect a result, each with steps, expected and observed. Then what you could not verify. No style notes or improvements.

## Close

Fix the reproduced defects, and nothing else; offer other ideas to the user instead of doing them. When the review has passed and its fixes are in, run `pcdd review --pass "who reviewed and what was fixed"`, with `--change <name>` if there is a change document. It records exactly the content that was reviewed and writes the line in `pcdd/reviews.md`. Before committing, `pcdd review` must answer `passed`. `stale` names what changed after the review: get a short pass over it and record that one. Without Git there is no content to identify: write `Review: PASS, who reviewed and what was fixed` in the change document, or as a closed line in `pcdd/reviews.md`. Keep a probe only as the regression test of a defect, merged into the existing test of that behavior. A project's own reviewer agent follows this too, unless the project instructions (`AGENTS.md`) expressly say otherwise. Then run `pcdd gate`.

A fix can break something nearby. Unless it is trivial, ask the same reviewer for one short pass over the fixes only. If the review shows a higher risk, move to that level.

For high risk, present a summary that does not require reading code: what changes, what could fail, what the reviews found, what was fixed, and what remains unverified. Wait for approval, quote it in the document, and then commit. That approval does not authorize push or publication.
