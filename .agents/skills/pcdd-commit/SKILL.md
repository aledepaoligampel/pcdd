---
name: pcdd-commit
description: Create a coherent Git commit within the user's authorized scope, preserving unrelated work and staging. Use for commit requests or explicit invocation; a review-only request does not authorize Git writes.
---

# PCDD Commit

A request to commit authorizes commits within its scope: state the message and paths and proceed. It never authorizes push, PR, merge, or publication; a push request may include the commits it needs. A request to review or propose changes nothing in Git. Follow the conventions of the current checkout, including worktrees.

1. Inspect status, staged and unstaged diffs, and new files. Work that is dirty or staged is not necessarily yours: ask only about what is ambiguous. If the changes have several intents, use `pcdd-commit-review`.
2. Close the checks: `pcdd gate`, `pcdd gate --database` if it applies, and the review that the risk level requires; `pcdd review` says whether what you are committing is what was reviewed. High risk also needs the user's approval of its summary; a general permission to commit does not replace it. The gate covers the whole working tree: if you commit only part of it, say so, or verify that part alone if it could break.
3. Leave out secrets, real environment files, keys, dependencies, builds, and scratch files.
4. Use the project's message convention or, without one, English Conventional Commits: `type(scope): imperative description`, up to 72 characters, with a body only to explain why. Reference real change, task, or spec IDs.
5. Stage explicit paths or hunks, never `git add .` or `git add -A`. Preserve existing staging and the unrelated parts of a file; if you cannot separate them safely, ask.
6. Review the staged diff, write the message to a temporary file, and run `git commit -F <file>`. Keep the user's identity, signing, and hooks: never bypass or reconfigure them, and never add `Co-Authored-By` or AI attribution. A hook or signing failure is a problem to solve, not to skip.
7. Check the resulting commit and the remaining status. Report hash, summary, checks, and pending work. Do not amend, reset, or force-push without authorization.

If nothing remains in scope, say so and do not create an empty commit.
