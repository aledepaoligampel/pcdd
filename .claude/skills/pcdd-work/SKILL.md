---
name: pcdd-work
description: Define, implement, or resume a substantial change in a PCDD project, preserving specs, tasks, and evidence across sessions. Also handles requests to save progress or continue where work stopped, in the user's language.
---

# PCDD Work

Follow `.pcdd/core.md`; read it if you have not. Read the CLI's plain output; add `--json` only when you need a field it does not print. If the CLI is missing, say so and keep the document by hand.

## The document

Create it with `pcdd new <name>`. The CLI reads `## Tasks`: keep that heading, put only tasks there, and use `- [ ] T1 (S1) description`, with a space for pending, `>` in progress, `!` blocked, or `x` completed, and unique IDs. Write the rest in the project's language and keep the headings of existing documents.

- **Specs (S#):** the user's quotation, verifiable behavior, and acceptance criterion. Mark agent proposals and inherited rules as such. Name the few behaviors worth protecting and where each is tested; a spec does not need its own test file. If the project keeps living specs in `pcdd/specs/`, say which rule each spec touches and update them as the `pcdd-specs` skill describes.
- **Tasks (T#):** linked to S#. Complete one when it meets its criterion and has evidence.
- **Evidence:** what was checked and on what, in a few lines. No raw output.
- **Continuation:** next concrete action, blocker, and what is unverified.
- **Log (L#):** requests, approvals, and decisions, quoted. Never invent approvals or hashes.

If the project has a roadmap, it tracks features; this document tracks tasks. Do not create a roadmap to duplicate it.

## Work

1. Recover the scope from project documents. Draft specs, separate confirmed decisions from proposals, and get approval before coding.
2. Before you edit something that other code uses, such as a shared function, a schema, or a contract, search for its consumers. Note in the document which ones you confirmed and which you only suspect, and the check that covers each. If you cannot tell which tests reach them, run more and say why.
3. Implement one task at a time. Update the document once, when the task is finished, with its state, evidence, and continuation.
4. When a task changes state, tell the user in one or two lines: the count from `pcdd status <name>`, what finished, and what follows or blocks. If the client has a native task list, mirror the tasks there with their IDs; the document stays the source.
5. At delivery, report behavior, checks, remaining risks, and how the user can try it. Acceptance stays pending until they confirm. If the review, the verification, or the user found a defect that this project had already fixed before, propose one prevention: a regression test, else a check in the gate, else a convention in the project instructions. Apply it only when the user approves.

## Save and resume

To save, update the continuation section: current task, next action, what is implemented and what is verified, relevant files and commit, decisions still open, and your own running processes. If no document exists and the work must survive the session, create a minimal one. Tell the user, in their language, that they can open a new session and ask to continue with that change. Saving does not complete tasks or authorize commits.

To resume, take the requested change, or ask if several are plausible. Read its continuation, the relevant tasks, and their specs; open Log only to resolve a doubt. Compare the note with the files and Git status, and keep later changes. Earlier approvals remain valid within their scope. A check on different content is not current evidence.
