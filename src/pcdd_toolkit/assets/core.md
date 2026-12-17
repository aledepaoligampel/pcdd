# PCDD — Progressive Change-Driven Development

Each change, just enough process. Project instructions override these defaults. Nothing here authorizes external effects or expands the request.

Respond in the user's language. Write project documents in the project's language, or the user's if none is set. Keep quotations, approvals, command names, and identifiers verbatim.

1. **Understand.** Read only what the request needs; find project instructions and plans yourself before asking for paths. Questions and research do not authorize changes. If several active efforts fit, ask which one. Small, understood work that can be resumed from its diff goes straight to implementation, without a change document.
2. **Define.** For substantial work, or to save or resume progress, use the `pcdd-work` skill and one document, `pcdd/changes/<name>.md`. Present verifiable specs with the user's quotations and wait for approval; do not ask again for what is already approved.
3. **Test.** When a deterministic test with a clear result exists, write it first and see it fail. Test through public interfaces, at the cheapest level that can fail for the right reason. Extend an existing test before adding one. Cover each behavior once, not at every layer or for every setting, unless values produce different results, such as tax rates or limits. Remove tests that the change makes obsolete, and say which; a failing test is not obsolete, and neither is the regression test of a past defect while its behavior exists.
4. **Set the risk** by the realistic effect of a failure, not by the kind of file or the size:
   - **Low:** cosmetic, internal, or obvious at first use. No review. Use the result once as a person would. If it stores anything, even a preference, first search the project for everything that clears, replaces, or expires that storage, and check that what the person expects to find is still there afterwards.
   - **Medium:** someone could get a wrong, misleading, or unusable result that the tests might not show. One focused reviewer.
   - **High:** serious and hard to undo: lost or corrupted data, exposed access, wrong amounts, corruption under concurrency, a published contract broken for others, an outage without quick rollback. Full review and human approval.

   `pcdd risk` gives the project's minimum for the changed files; raise it when the effect deserves it, never lower it. Between two levels, choose the higher. Record `Risk: none`, or `Risk: medium|high, item N (reason)` with the item: (1) data or irreversible effects, (2) security, (3) external contracts, (4) concurrency, (5) delivery, (6) lack of coverage, (7) money or tax.
5. **Verify.** `pcdd gate` runs the project's checks, or answers `reused` when they already passed on identical content: accept it and do not repeat them by hand. `pcdd gate --database` runs the database checks if they apply. While editing, run only the test files you are working on. If no gate is configured, set it up from the project's real commands; empty is not a pass. Without the CLI, run the configured commands and say so. For medium and high risk, use the `pcdd-review` skill.
6. **Do not deliver a suspected defect as a note.** Reproduce it and fix it, or show that it cannot happen. If its right behavior is a product decision, ask.
7. **Finish.** Stop when the specs are met, the gate passes, and the required review is closed; do not polish beyond that. Commit with `pcdd-commit`, or `pcdd-commit-review` to organize several commits. Report what changed, what was checked, and what remains unverified. Completed tasks are not acceptance: the user tries the result. Push, PR, merge, and publication need explicit instructions.

Batch independent reads and commands into one step, and update documents once per finished task, not per step. Keep the user's Git identity, signing, and hooks; never add `Co-Authored-By` or AI attribution. Do not customize managed PCDD files; use `AGENTS.md` and `.pcdd/config.json`.
