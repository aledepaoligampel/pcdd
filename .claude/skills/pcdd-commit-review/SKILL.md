---
name: pcdd-commit-review
description: Review pending Git changes and organize them into coherent commits by intent and dependency. Use for organizing commits or explicit invocation; honor review-only requests without changing the index or history.
---

# PCDD Commit Review

Organizes history; it does not replace the risk review in `pcdd-review`. An explicit invocation authorizes the commits within its scope, unless the user asks only for a review or a plan. It never authorizes push, PR, merge, or rewriting history.

1. Inspect status, staged and unstaged diffs, and new files. Identify the authorized work and ask only about ambiguity that affects it.
2. Group by intent and dependency. Each commit makes sense alone, with its tests and documents. Keep high-risk work apart from unrelated changes. Do not split what would leave a broken step, or split by line count.
3. Present a numbered plan: message, paths or hunks, dependencies, and exclusions. If only a review was requested, stop here.
4. Put prerequisites first. Passing on the final tree does not prove that an intermediate commit works: verify a commit alone when it could break, and reuse the gate's result otherwise.
5. Create each commit with `pcdd-commit`, preserving unrelated staging and work.
6. Compare the result with the plan and report hashes, exclusions, and remaining work. If the remote diverged, report it; do not rebase or force anything without authorization.
