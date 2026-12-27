//! Command line: what each command accepts, and its help in the chosen language.
use crate::sys::{env, Fail, Res};
use crate::ui::Ui;
use serde_json::Value;

const COMMANDS: [&str; 14] = ["init", "update", "doctor", "rollback", "recover", "new", "status", "gate", "risk", "review", "tests",
                              "specs", "stats", "language"];

#[derive(Default, Debug)]
pub struct Args {
    pub command: String,
    pub project: String,
    pub change: Option<String>,
    pub language: Option<String>,
    pub adapters: Option<String>,
    pub base: Option<String>,
    pub note: Option<String>,
    pub since: Option<String>,
    pub dry_run: bool,
    pub force: bool,
    pub database: bool,
    pub csv: bool,
}

struct Choice {
    flag: &'static str,
    /// What the help calls its value; an empty one means that it takes none.
    value: &'static str,
    help: &'static str,
}

const COMMON: [Choice; 3] = [
    Choice { flag: "--help", value: "", help: "help" },
    Choice { flag: "--lang", value: "{es,en}", help: "lang_help" },
    Choice { flag: "--json", value: "", help: "json_help" },
];

fn choices(command: Option<&str>) -> &'static [Choice] {
    match command {
        None => &[Choice { flag: "--version", value: "", help: "version_help" },
                  Choice { flag: "--project", value: "PROJECT", help: "project_help" }],
        Some("init" | "update") => &[Choice { flag: "--dry-run", value: "", help: "dry_help" },
                                     Choice { flag: "--adapters", value: "ADAPTERS", help: "adapters_help" }],
        Some("gate") => &[Choice { flag: "--force", value: "", help: "force_help" },
                          Choice { flag: "--database", value: "", help: "database_help" }],
        Some("risk") => &[Choice { flag: "--base", value: "BASE", help: "base_help" }],
        Some("review") => &[Choice { flag: "--pass", value: "NOTE", help: "pass_help" },
                            Choice { flag: "--change", value: "CHANGE", help: "review_change_help" }],
        Some("tests") => &[Choice { flag: "--allow", value: "REASON", help: "allow_help" }],
        Some("stats") => &[Choice { flag: "--since", value: "SINCE", help: "since_help" },
                           Choice { flag: "--change", value: "CHANGE", help: "stats_change_help" },
                           Choice { flag: "--csv", value: "", help: "csv_help" }],
        Some(_) => &[],
    }
}

/// The argument without a flag that a command takes: its name in the help, its text, and whether it is needed.
fn positional(command: &str) -> Option<(&'static str, &'static str, bool)> {
    match command {
        "new" => Some(("change", "change_help", true)),
        "status" => Some(("change", "status_change_help", false)),
        "language" => Some(("{es,en,auto}", "preference_help", false)),
        _ => None,
    }
}

fn reject<T>(ui: &Ui, command: Option<&str>) -> Res<T> {
    if !ui.machine {
        ui.warn(&usage(ui, command));
    }
    ui.error(&Fail::Invalid("Invalid arguments; run pcdd --help".into()), "arguments");
    Err(Fail::Exit(2))
}

/// A value may start with a dash when it reads as text, such as "- fixed two defects", or as a number.
fn is_flag(command: Option<&str>, item: &str) -> bool {
    let joined = |flag: &str| COMMON.iter().chain(choices(command)).any(|choice| choice.flag == flag);
    item.len() > 1 && item.starts_with('-')
        && (item.split_once('=').is_some_and(|(flag, _)| joined(flag)) || (!item.contains(' ') && item.parse::<f64>().is_err()))
}

pub fn parse(ui: &Ui, argv: &[String]) -> Res<Args> {
    let mut args = Args { project: ".".into(), ..Args::default() };
    let mut command: Option<&'static str> = None;
    let (mut unknown, mut only_values) = (false, false);
    let mut items = argv.iter().peekable();
    while let Some(item) = items.next() {
        if item == "--" && !only_values {
            only_values = true;
            continue;
        }
        if only_values || !is_flag(command, item) {
            match command {
                None => match COMMANDS.iter().find(|name| *name == item) {
                    Some(name) => {
                        command = Some(name);
                        args.command = item.clone();
                    }
                    None => return reject(ui, None),
                },
                Some("language") if args.language.is_none() => {
                    if !["es", "en", "auto"].contains(&item.as_str()) {
                        return reject(ui, command);
                    }
                    args.language = Some(item.clone());
                }
                Some("new" | "status") if args.change.is_none() => args.change = Some(item.clone()),
                Some(_) => unknown = true,
            }
            continue;
        }
        let (flag, joined) = match item.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (if item == "-h" { "--help" } else { item.as_str() }, None),
        };
        let Some(choice) = COMMON.iter().chain(choices(command)).find(|choice| choice.flag == flag) else {
            unknown = true;
            continue;
        };
        let value = match (choice.value.is_empty(), joined) {
            (true, None) => String::new(),
            (true, Some(_)) => return reject(ui, command),
            (false, Some(value)) => value,
            (false, None) => match items.next_if(|next| *next != "--" && !is_flag(command, next)) {
                Some(value) => value.clone(),
                None => return reject(ui, command),
            },
        };
        match flag {
            "--help" => {
                ui.help(&help(ui, command));
                return Err(Fail::Exit(0));
            }
            "--version" => {
                ui.version();
                return Err(Fail::Exit(0));
            }
            "--lang" if !["es", "en"].contains(&value.as_str()) => return reject(ui, command),
            "--project" => args.project = value,
            "--dry-run" => args.dry_run = true,
            "--adapters" => args.adapters = Some(value),
            "--force" => args.force = true,
            "--database" => args.database = true,
            "--base" => args.base = Some(value),
            "--pass" | "--allow" => args.note = Some(value),
            "--change" => args.change = Some(value),
            "--since" => args.since = Some(value),
            "--csv" => args.csv = true,
            _ => {}
        }
    }
    if command.is_none() || (command == Some("new") && args.change.is_none()) {
        return reject(ui, command);
    }
    if unknown { reject(ui, None) } else { Ok(args) }
}

fn width() -> usize {
    env("COLUMNS").and_then(|value| value.parse().ok()).filter(|value| *value > 0).unwrap_or(80usize).saturating_sub(2).max(30)
}

fn command_list() -> String {
    format!("{{{}}}", COMMANDS.join(","))
}

fn length(text: &str) -> usize {
    text.chars().count()
}

fn usage(ui: &Ui, command: Option<&str>) -> String {
    let program = command.map_or("pcdd".to_owned(), |command| format!("pcdd {command}"));
    let mut options = vec!["[-h]".to_owned()];
    for choice in COMMON[1..].iter().chain(choices(command)) {
        options.push(format!("[{}]", [choice.flag, choice.value].join(" ").trim_end()));
    }
    let values: Vec<String> = match command {
        None => vec![command_list(), "...".into()],
        Some(command) => positional(command)
            .map(|(name, _, needed)| if needed { name.to_owned() } else { format!("[{name}]") }).into_iter().collect(),
    };
    let start = format!("{}: {program}", ui.text("usage", &Value::Null));
    let whole = [vec![start.clone()], options.clone(), values.clone()].concat().join(" ");
    if length(&whole) <= width() {
        return whole + "\n";
    }
    let indent = " ".repeat(length(&start) + 1);
    let mut lines = vec![start];
    let mut fill = |parts: Vec<String>| {
        for part in parts {
            let line = lines.last_mut().expect("there is always a line");
            if line.is_empty() {
                *line = indent.clone() + &part;
            } else if length(line) + 1 + length(&part) <= width() {
                *line += &format!(" {part}");
            } else {
                lines.push(indent.clone() + &part);
            }
        }
        lines.push(String::new());
    };
    fill(options);
    fill(values);
    lines.retain(|line| !line.is_empty());
    lines.join("\n") + "\n"
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is always a line");
        if line.is_empty() {
            line.push_str(word);
        } else if length(line) + 1 + length(word) <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

fn help(ui: &Ui, command: Option<&str>) -> String {
    let text = |key: &str| ui.text(key, &Value::Null);
    let options: Vec<(usize, String, String)> = COMMON.iter().chain(choices(command)).map(|choice| {
        let name = if choice.flag == "--help" { "-h, --help" } else { choice.flag };
        (2, [name, choice.value].join(" ").trim_end().to_owned(), text(choice.help))
    }).collect();
    let values: Vec<(usize, String, String)> = match command {
        None => std::iter::once((2, command_list(), String::new()))
            .chain(COMMANDS.iter().map(|name| (4, (*name).to_owned(), text(&format!("command_{name}"))))).collect(),
        Some(command) => positional(command).map(|(name, help, _)| (2, name.to_owned(), text(help))).into_iter().collect(),
    };
    let column = values.iter().chain(&options).map(|(indent, name, _)| indent + length(name) + 2).max().unwrap_or(0).min(24);
    let description = command.map_or("description".to_owned(), |command| format!("command_{command}"));
    let mut out = format!("{}\n{}\n", usage(ui, command), wrap(&text(&description), width()).join("\n"));
    for (title, rows) in [("commands", values), ("options", options)] {
        if rows.is_empty() {
            continue;
        }
        out += &format!("\n{}:\n", text(title));
        for (indent, name, help) in rows {
            let mut line = " ".repeat(indent) + &name;
            if help.is_empty() || length(&line) + 2 > column {
                out += &(line + "\n");
                line = String::new();
            }
            for part in wrap(&help, width().saturating_sub(column).max(11)).iter().filter(|part| !part.is_empty()) {
                let gap = " ".repeat(column - length(&line));
                out += &(line + &gap + part + "\n");
                line = String::new();
            }
        }
    }
    out
}
