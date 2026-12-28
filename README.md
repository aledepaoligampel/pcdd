# PCDD

**Progressive Change-Driven Development**

Each change, just enough process.

PCDD is a local toolkit for working with AI coding agents: a command-line program written in Rust and the instructions that agents follow. It helps a person and an agent agree on a change, keep enough context to resume it, and verify the result before calling it done.

The idea is to add structure as the work needs it. A small, well-understood fix can proceed directly. A substantial change gets approved specifications, tasks, and evidence. Review follows the risk, which depends on the effect of a failure and not on the size of the change:

- **Low:** cosmetic, internal, or obvious at first use. No review.
- **Medium:** someone could get a wrong or unusable result that the tests might not show. One independent reviewer.
- **High:** serious and hard to undo, such as lost data, exposed access, or wrong amounts. Two independent reviewers, and your approval before the commit.

## How it works

1. **Understand the request.** The agent reads relevant project context and resolves decisions that affect the work.
2. **Define the change.** For substantial work, record verifiable specifications and get approval before implementation.
3. **Implement and verify.** Use test-first development when there is a deterministic test and a clear expected result; otherwise record the alternative evidence. Run the project's checks and the review that the risk asks for.
4. **Keep continuity.** Record tasks, evidence, and the next step in a change document so a new session can pick up the work.
5. **Accept the result.** The user tests the outcome before the change is considered complete. Commits and publication follow the project's authorization rules.

The starting context stays small: a short core points the agent to relevant instructions and project files. Detailed skills are loaded when needed.

## PCDD, SDD, and ODD

These approaches overlap. The comparison below describes their organizing ideas; individual implementations can differ.

| Approach | Organizing idea | Practical emphasis |
| --- | --- | --- |
| **SDD — Spec-Driven Development** | Use a specification to guide implementation and verification. | Make intended behavior explicit and carry it through planning, code, and checks. |
| **ODD — Organic Driven Development** | Adapt the workflow to the request and available context. | Handle understood work directly and preserve context for substantial work. |
| **PCDD — Progressive Change-Driven Development** | Organize work around a change, adding definition and checks as needed. | Use approved specifications for substantial work, independent review for medium and high risk, and local records for continuation and acceptance. |

PCDD uses specifications and adapts process to the work. Its concrete choices are a local CLI, Markdown change records, project-owned gates, and agent skills. It does not require an external memory service or a particular application stack. No advantage over these approaches in tokens, development time, or quality has been established.

## What's included

- **Codex, Claude Code, and Antigravity adapters**, installed in the target project.
- **Five skills:** `pcdd-work`, `pcdd-review`, `pcdd-commit`, `pcdd-commit-review`, and `pcdd-specs`.
- **Living specs (optional):** one short file per module with the business rules in force, checked by `pcdd specs`.
- **Usage without extra steps:** `pcdd stats` reads the token counters that Claude Code and Codex already log for the project; the agent runs nothing to produce them.
- **Project checks:** `pcdd gate` runs the checks you configure and reuses the result while nothing changes; `pcdd risk` reports the minimum risk of the changed files, from the delicate areas you declare; `pcdd review` says whether what you are about to commit is what was reviewed.
- **Test limit (optional):** the gate stops a change that adds far more test lines than code, unless you allow it; `pcdd tests` shows the count.
- **Pending reviews:** a review that could not be done is recorded, and `pcdd status` lists it until it is closed.
- **Installation and maintenance:** preview changes, check an installation, update managed files, and recover or roll back transactions.
- **Change records:** specifications, task states, verification evidence, and continuation notes.
- **Progress:** task counts per change, available as human-readable output or JSON.
- **English and Spanish CLI output.** Agent responses follow the user's language; project documents follow the project's conventions.

## Try it

PCDD is a single program of about 2 MB. It does not need Python, Node, or a background service. On macOS or Linux, one line downloads it and checks it:

```sh
curl -fsSL https://pcdd.dev/install.sh | sh
```

On Windows, download `pcdd-x86_64-pc-windows-msvc.tar.gz` from the [latest release](https://github.com/aledepaoligampel/pcdd/releases/latest), extract it and put `pcdd.exe` in a folder on your `PATH`.

Open a new terminal if `pcdd` is not found. To upgrade, repeat the same step. If you installed PCDD with uv, the line above upgrades that copy; with pipx, run `pipx upgrade pcdd`.

With [Rust](https://rustup.rs/), `cargo install --git https://github.com/aledepaoligampel/pcdd` builds the latest `main`.

Then work from the project where you want to use PCDD:

```sh
cd /path/to/your-project
pcdd init --dry-run
pcdd init
pcdd doctor
```

`init` installs Codex and Claude Code by default. Select Antigravity with `pcdd init --adapters antigravity`, or combine adapters with commas, such as `--adapters codex,claude,antigravity`. Codex and Antigravity share `AGENTS.md` and the five skills in `.agents/skills/`; Claude Code also uses `CLAUDE.md` and `.claude/skills/`. Review the preview before applying it. Existing installations keep their adapter selection when updated.

Use `--project /path/to/your-project` before the subcommand to target a project without changing directories.

Open a new agent session in the target project and describe the change you want. The installed instructions guide the agent through the appropriate workflow. Configure real project checks before committing; a fresh installation has no gate commands yet.

See [usage and recovery](USAGE.md), [design](docs/design.md), and the [roadmap](docs/roadmap.md) for details. These project documents are currently in Spanish.

## Speed

Version 0.11 replaced the Python program with one written in Rust. Commands, output, and project files stayed the same; the wait got shorter:

| Command | 0.10 (Python) | 0.11 (Rust) | Faster |
| --- | --- | --- | --- |
| `pcdd status <change>` | 33.6 ms | 3.4 ms | 9.9× |
| `pcdd status` | 37.0 ms | 5.0 ms | 7.4× |
| `pcdd gate`, reusing a result | 88.6 ms | 38.1 ms | 2.3× |
| `pcdd risk` | 94.2 ms | 53.6 ms | 1.8× |

Median of 20 rounds on an Apple M4 Pro, in a generated project of about 1,000 files; repeat it with [`bench/latency.py`](bench/latency.py). This is the time PCDD itself takes, not the agent's model or your project's checks.

## Development

The program is in `src/*.rs`; the instructions and texts it installs are in `src/pcdd_toolkit/` and are built into it. With [Rust](https://rustup.rs/):

```sh
cargo build --release  # leaves the program in target/release/pcdd
make ready             # runs the test suite
```

The site pages come from `cargo run --release --example build_site`. Python is only used by the benchmarks in `bench/` and to package releases.

PCDD is released under the [MIT License](LICENSE).

## Current scope

PCDD is an early toolkit. Antigravity installation is covered by CLI tests, with a discovery and continuation pilot in Antigravity CLI. Behavior in the graphical IDE has not been verified; check discovery in the client you use. The CLI manages files and records; the instructions guide agent behavior. It does not technically enforce every workflow rule or guarantee that a model follows it.

Task counts measure completed tasks, not effort. Project checks and human acceptance remain necessary.
