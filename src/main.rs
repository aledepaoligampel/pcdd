//! PCDD: local, dependency-free project workflow kit.
mod args;
mod budget;
mod changes;
mod checks;
mod git;
mod json;
mod log;
mod project;
mod reviews;
mod specs;
mod stats;
mod sys;
mod ui;

use args::Args;
use git::Git;
use project::{Project, VERSION};
use serde_json::{json, Value};
use sys::{conflict, fsdecode, Fail, Res};
use ui::Ui;

fn main() {
    log::ignore_size_signal();
    let argv: Vec<String> = std::env::args_os().skip(1).map(|item| fsdecode(&item)).collect();
    let machine = argv.iter().any(|item| item == "--json");
    let mut explicit = None;
    for (index, item) in argv.iter().enumerate() {
        if item == "--lang" && index + 1 < argv.len() {
            explicit = Some(argv[index + 1].as_str());
        } else if let Some(language) = item.strip_prefix("--lang=") {
            explicit = Some(language);
        }
    }
    // Only these reports depend on the language.
    let localized = argv.iter().any(|item| matches!(item.as_str(), "language" | "-h" | "--help"));
    let (ui, result) = match ui::detect_language(explicit, !machine || localized) {
        Ok(language) => {
            let ui = Ui::new(&language, machine);
            let result = args::parse(&ui, &argv).and_then(|args| run(&args, &ui));
            (ui, result)
        }
        Err(error) => (Ui::new("es", machine), Err(error)),
    };
    let code = match result {
        Ok(()) => 0,
        Err(Fail::Exit(code)) => code,
        Err(error) => {
            ui.error(&error, if matches!(error, Fail::Conflict(_)) { "conflict" } else { "invalid_state" });
            1
        }
    };
    std::process::exit(code);
}

/// Prints a report, and ends with an error when what it says is a failure.
fn answer(ui: &Ui, command: &str, report: &Value, failed: bool) -> Res<()> {
    ui.result(command, report);
    if failed { Err(Fail::Exit(1)) } else { Ok(()) }
}

fn run(args: &Args, ui: &Ui) -> Res<()> {
    let command = args.command.as_str();
    if command == "language" {
        if let Some(language) = &args.language {
            ui::save_language(language)?;
        }
        return answer(ui, command, &ui::language_report(ui, args.language.as_deref()), false);
    }
    let project = Project::new(&args.project)?;
    match command {
        "gate" => {
            // No lock or animation: it can take minutes and shows its commands' own output.
            let config = checks::settings(&project)?;
            // Not with --json: a program may read both outputs together.
            let announce = |path: &str| if !ui.machine { ui.announce_log(path) };
            let options = checks::Options { database: args.database, force: args.force, machine: ui.machine, announce: &announce };
            let report = checks::run_gate(&Git::new(&project.root, false), &config, &options)?;
            return answer(ui, command, &report, report["result"] == "failed");
        }
        "specs" => {
            project.pending()?;
            project.installation()?;
            let report = specs::specs_report(&project);
            return answer(ui, command, &report, has_problems(&report));
        }
        "stats" => {
            project.installation()?;
            if let Some(change) = &args.change {
                changes::change_path(change)?;
            }
            let report = stats::stats_report(&project.root, args.since.as_deref(), args.change.as_deref())?;
            if args.csv && !ui.machine {
                ui.raw(&stats::stats_csv(&report));
                return Ok(());
            }
            return answer(ui, command, &report, false);
        }
        "init" | "update" => ui.logo(),
        _ => {}
    }
    let readonly = args.dry_run || matches!(command, "doctor" | "status" | "risk") || (matches!(command, "review" | "tests") && args.note.is_none());
    let report = ui.step(command, || {
        if readonly { execute(&project, args) } else { project.locked(|| execute(&project, args)) }
    })?;
    answer(ui, command, &report, false)
}

fn has_problems(report: &Value) -> bool {
    report["problems"].as_array().is_some_and(|problems| !problems.is_empty())
}

fn execute(project: &Project, args: &Args) -> Res<Value> {
    match args.command.as_str() {
        "init" | "update" => project.install(args),
        "rollback" | "recover" => project.restore(args.command == "recover"),
        "doctor" => doctor(project),
        "new" => changes::create(project, args.change.as_deref().unwrap_or_default()),
        "risk" => {
            let config = checks::settings(project)?;
            let git = Git::new(&project.root, true);
            let mut report = checks::risk_floor(&git, &config, args.base.as_deref())?;
            report["review"] = reviews::review_state(&git)?;
            report["review_due"] = checks::review_due(&report["level"], &report["review"]["state"]);
            Ok(report)
        }
        "tests" => {
            let config = checks::settings(project)?;
            let git = Git::new(&project.root, args.note.is_none());
            match &args.note {
                None => budget::budget_state(&git, &config),
                Some(note) => budget::allow(&git, &config, note),
            }
        }
        "review" => review(project, args),
        _ => changes::status(project, args.change.as_deref()),
    }
}

fn doctor(project: &Project) -> Res<Value> {
    if project.read(".pcdd/lock")?.is_some() {
        return conflict("Active or stale lock: verify owning process before removing .pcdd/lock");
    }
    project.pending()?;
    let manifest = project.installation()?;
    project.verify_files(&manifest)?;
    let config = checks::settings(project)?;
    let mut warnings = Vec::new();
    if config["gate"].as_array().is_none_or(Vec::is_empty) {
        warnings.push("Configure project gate before committing");
    }
    if has_problems(&specs::specs_report(project)) {
        warnings.push("Living specs have problems; run pcdd specs");
    }
    let model = project.installed_model(&manifest)?;
    if model.as_deref() != checks::reviewer_model(&config) {
        warnings.push("The model of the reviewer changed; run pcdd update");
    }
    let models = model.map_or_else(|| json!({}), |model| json!({"claude": {"review_medium": model}}));
    Ok(json!({"installed": manifest["version"], "cli": VERSION, "adapters": manifest["adapters"], "models": models, "warnings": warnings}))
}

fn review(project: &Project, args: &Args) -> Res<Value> {
    project.pending()?;
    project.installation()?;
    let git = Git::new(&project.root, args.note.is_none());
    let Some(note) = &args.note else {
        return reviews::review_state(&git);
    };
    if let Some(change) = &args.change {
        if project.read(&changes::change_path(change)?)?.is_none() {
            return conflict("Change document not found");
        }
    }
    // One line, with nothing in it that the ledger reads as a checkbox.
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ").replace('[', "(").replace(']', ")");
    if note.is_empty() {
        return conflict("A review needs a note: who reviewed and what was fixed");
    }
    reviews::record_review(&git, &note, |report| {
        // The ledger keeps what a person reads later; the receipt keeps the exact content.
        let about = args.change.as_ref().map_or(String::new(), |change| format!("change {change}; "));
        let text = |name: &str| report[name].as_str().unwrap_or_default().to_owned();
        let files = if report["files"] == 1 { "file" } else { "files" };
        changes::write_review(project, &format!("- [x] {} Review: PASS, {note} ({about}{} {files}; {})\n",
                                                &text("reviewed_at")[..10], report["files"], text("id")))
    })
}
