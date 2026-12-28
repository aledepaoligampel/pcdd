# PCDD — Project conventions

- Maintain agent instructions and distributed templates in English. The public README is in English; other project documentation stays in Spanish. Code, identifiers, tests, and commit messages use English.
- Feature status lives in `docs/roadmap.md` and work records in `pcdd/changes/<change>.md`; both are kept local and not versioned. Load only relevant specs/tasks and continuation notes; consult Log when a decision needs clarification.
- Architecture and distribution decisions: `docs/design.md`. Usage: `USAGE.md`. Verification evidence: `docs/verification.md`, kept local and not versioned.
- Use this checkout's CLI: `cargo run -q --release --` followed by the command, from the repository root (add `--json` for machine-readable output). Do not rely on a different PCDD installation from PATH.
- The CLI is a single Rust program without runtime dependencies. Its tests (`tests/suite/`) run the binary on temporary projects; there is no database gate. Gate commands live in `.pcdd/config.json`.
- Commits require explicit authorization; implementation or spec approval alone does not authorize committing. Follow the high-risk checkpoint in the installed core when applicable.
- CLI code lives in `src/*.rs`; the texts it embeds, in `src/pcdd_toolkit/`. The version's single source is `Cargo.toml`; `pyproject.toml` packs the program as a wheel for PyPI. The pages of `site/` are generated: `cargo run --release --example build_site`.
- Develop distributed instructions in `src/pcdd_toolkit/assets/`. The installed `.pcdd/core.md` and adapter skills are managed snapshots, not editable sources. Keep them fixed while implementing instruction changes. After validation, preview and explicitly refresh this installation with this checkout's `update --dry-run` and `update` within the authorized scope; use a new client session to load refreshed skills. Do not update them automatically during a change.
<!-- pcdd:begin -->
Read `.pcdd/core.md` for the workflow. Load only relevant skills.
<!-- pcdd:end -->
