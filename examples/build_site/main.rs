//! Generates the pages of site/ from one template and the strings of each language.
//!
//! Usage: cargo run --release --example build_site [-- --check]
//!
//! The site is served as plain files, without a build on the host. Run it after editing the copy, the
//! markup or the version, and commit the output. --check fails if the committed pages are out of date.
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const REPO: &str = "https://github.com/aledepaoligampel/pcdd";
const INSTALL: &str = "curl -fsSL https://pcdd.dev/install.sh | sh";
const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
const NODES: [&str; 9] = ["ctx", "specs", "tasks", "impl", "checks", "evidence", "review", "approve", "accept"];
const LEVELS: [&[&str]; 3] = [&["ctx", "impl", "checks", "accept"], &["ctx", "specs", "tasks", "impl", "checks", "evidence", "review", "accept"], &NODES];
/// Milliseconds in 0.10 (Python) and 0.11 (Rust), from bench/latency.py. The widths and times of the bars are in site.css.
const RUNS: [(&str, f64, f64); 4] = [("pcdd status &lt;change&gt;", 33.6, 3.4), ("pcdd status", 37.0, 5.0), ("pcdd gate", 88.6, 38.1), ("pcdd risk", 94.2, 53.6)];

pub fn site() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("site")
}

/// The strings of both languages. Spanish says only what it changes.
pub fn strings() -> [Value; 2] {
    let read = |text: &str| serde_json::from_str::<Map<String, Value>>(text).expect("valid strings");
    let english = read(include_str!("en.json"));
    let mut spanish = english.clone();
    spanish.extend(read(include_str!("es.json")));
    [Value::Object(english), Value::Object(spanish)]
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a text")
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

fn join(items: impl Iterator<Item = String>) -> String {
    items.collect()
}

fn command_box(t: &Value) -> String {
    format!("<div class=\"cmd beam\"><code><span class=\"p\">$ </span>{INSTALL}</code><button type=\"button\" hidden \
             data-copy=\"{INSTALL}\" data-done=\"{}\" aria-label=\"{}\">{}</button></div>",
            text(&t["copied"]), text(&t["copy_label"]), text(&t["copy"]))
}

fn head(t: &Value, section: &str) -> String {
    let part = |name: &str| t[format!("{section}_{name}")].as_str();
    let lead = part("lead").map(|lead| format!("<p class=\"lead\">{lead}</p>")).unwrap_or_default();
    format!("<div class=\"head reveal\"><p class=\"eyebrow\">{}</p><h2>{}</h2>{lead}</div>", part("eyebrow").unwrap(), part("h2").unwrap())
}

fn tabs(t: &Value, name: &str, current: usize) -> String {
    let buttons = join(list(&t["levels"]).iter().enumerate().map(|(index, level)| {
        format!("<button type=\"button\" aria-pressed=\"{}\"><small>{}</small><span>{}</span></button>",
                index == current, text(&level[0]), text(&level[1]))
    }));
    format!("<div class=\"tabs\" role=\"group\" aria-label=\"{}\" data-tabs=\"{name}\">{buttons}</div>", text(&t["group"]))
}

fn levels(t: &Value) -> String {
    join(list(&t["levels"]).iter().enumerate().map(|(index, level)| {
        let part = |at: usize| text(&level[at]);
        let nodes = join(NODES.iter().zip(list(&t["nodes"])).map(|(id, name)| {
            let on = LEVELS[index].contains(id);
            let skipped = if on { String::new() } else { format!("<span class=\"sr\"> ({})</span>", text(&t["skipped"])) };
            let key = if matches!(*id, "review" | "approve" | "accept") { " key" } else { "" };
            format!("<li class=\"{}{key}\">{}{skipped}</li>", if on { "on" } else { "off" }, text(name))
        }));
        format!("<div class=\"level{}\" data-panel=\"levels\"><div class=\"pipe\"><div class=\"nodes-w\"><span aria-hidden=\"true\" \
                 class=\"wire\"></span><ol class=\"nodes\">{nodes}</ol></div><div class=\"detail\"><div><h3><span class=\"tabtag\">{}: \
                 </span>{}</h3><p>{}</p></div><div class=\"riskbox\"><span>{}</span><b>{}</b><span>{}</span></div></div></div></div>",
                if index == 1 { " cur" } else { "" }, part(1), part(2), part(3), text(&t["risk_h"]), part(4), part(5))
    }))
}

fn compare(t: &Value) -> String {
    join(list(&t["x_sets"]).iter().enumerate().map(|(index, set)| {
        let columns = join(list(&t["x_names"]).iter().enumerate().map(|(at, name)| {
            let (steps, mine) = (list(&set[at + 1]), at == 2);
            let items = join(steps.iter().map(|step| {
                let key = if mine && list(&t["x_key"]).contains(step) { " class=\"key\"" } else { "" };
                format!("<li{key}>{}</li>", text(step))
            }));
            let count = steps.len();
            format!("<div class=\"col{}\"><header><div><b>{}</b><small>{}</small></div><span>{count} {}</span></header>\
                     <div class=\"meter\"><i class=\"w{count}\"></i></div><ul class=\"steps\">{items}</ul></div>",
                    if mine { " me2" } else { "" }, text(&name[0]), text(&name[1]), text(&t["x_step"][usize::from(count != 1)]))
        }));
        format!("<div class=\"cmpset{}\" data-panel=\"cmp\"><h3 class=\"tabtag cmph\">{}</h3><div class=\"cols\">{columns}</div>\
                 <div class=\"cmpnote\"><p>{}</p><p>{}</p></div></div>",
                if index == 0 { " cur" } else { "" }, text(&t["levels"][index][1]), text(&set[0]), text(&t["x_disclaimer"]))
    }))
}

fn runs(t: &Value) -> String {
    let number = |value: f64, digits: usize| {
        let shown = format!("{value:.digits$}");
        if t["lang"] == "es" { shown.replace('.', ",") } else { shown }
    };
    join(RUNS.iter().enumerate().map(|(index, (command, old, new))| {
        let note = if *command == "pcdd gate" { format!("<small>{}</small>", text(&t["v_reused"])) } else { String::new() };
        let faster = old / new;
        format!("<li><div class=\"what\"><code>{command}</code>{note}</div><div class=\"lanes\">\
                 <div><i class=\"old o{index}\"></i><span><span class=\"sr\">Python: </span>{} ms</span></div>\
                 <div><i class=\"n{index}\"></i><span><span class=\"sr\">Rust: </span>{} ms</span></div></div><b>{}×</b></li>",
                number(*old, 1), number(*new, 1), number(faster, usize::from(faster < 9.5)))
    }))
}

fn versioned(name: &str) -> String {
    let content = std::fs::read(site().join("assets").join(name)).expect("an asset");
    let digest: String = Sha256::digest(content).iter().take(5).map(|byte| format!("{byte:02x}")).collect();
    format!("/assets/{name}?v={digest}")
}

fn structured_data(t: &Value) -> String {
    json!({
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "PCDD",
        "alternateName": "Progressive Change-Driven Development",
        "description": t["description"],
        "url": format!("https://pcdd.dev{}", text(&t["path"])),
        "inLanguage": t["lang"],
        "applicationCategory": "DeveloperApplication",
        "operatingSystem": "macOS, Linux, Windows",
        "softwareVersion": PACKAGE_VERSION,
        "license": "https://opensource.org/licenses/MIT",
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
        "downloadUrl": format!("{REPO}/releases/latest"),
        "sameAs": [REPO, "https://pypi.org/project/pcdd/"],
    }).to_string().replace("</", "<\\/")
}

/// Puts each value where the template names it. A name without a value is a mistake.
fn fill(template: &str, value: impl Fn(&str) -> String) -> String {
    let mut parts = template.split("{{");
    let mut page = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once("}}").expect("a closed name");
        page += &value(name);
        page += rest;
    }
    page
}

fn page(t: &Value) -> String {
    let icons: Value = serde_json::from_str(include_str!("icons.json")).expect("valid icons");
    let short = PACKAGE_VERSION.rsplit_once('.').expect("a version").0;
    let english = t["lang"] == "en";
    let command = |line: &Value| if line[0] == "cmd" { format!("$ {}", text(&line[1])) } else { text(&line[1]).to_owned() };
    fill(include_str!("page.html"), |name| match name {
        "css" => versioned("site.css"),
        "js" => versioned("site.js"),
        "repo" => REPO.into(),
        "version" => format!("v{short}"),
        "footer" => text(&t["footer"]).replace("{version}", &format!("v{short}")),
        "logo" => text(&icons["logo"]).into(),
        "star_icon" => text(&icons["star"]).into(),
        "github_icon" => text(&icons["github"]).into(),
        "locale" => if english { "en_US" } else { "es_AR" }.into(),
        "other_locale" => if english { "es_AR" } else { "en_US" }.into(),
        "structured_data" => structured_data(t),
        "cmd_box" => command_box(t),
        "level_tabs" => tabs(t, "levels", 1),
        "level_panels" => levels(t),
        "compare_tabs" => tabs(t, "cmp", 0),
        "compare_panels" => compare(t),
        "guards" => join(list(&t["g_cards"]).iter().map(|card| {
            format!("<div class=\"card feat reveal\"><code>{}</code><h3>{}</h3><p>{}</p></div>", text(&card[0]), text(&card[1]), text(&card[2]))
        })),
        "runs" => runs(t),
        "facts" => join(list(&t["v_facts"]).iter().map(|fact| format!("<p><b>{}</b>{}</p>", text(&fact[0]), text(&fact[1])))),
        "navlinks" => join(["why", "how", "start", "compare"].iter().zip(list(&t["nav"]))
            .map(|(id, name)| format!("<a href=\"#{id}\">{}</a>", text(name)))),
        "lang_sw" if english => "<span aria-current=\"page\">EN</span><a href=\"/es/\" lang=\"es\" hreflang=\"es\">ES</a>".into(),
        "lang_sw" => "<a href=\"/\" lang=\"en\" hreflang=\"en\">EN</a><span aria-current=\"page\">ES</span>".into(),
        "alternatives" => list(&t["alt"]).iter().map(|item| format!("<span>{}</span>", text(item))).collect::<Vec<_>>().join(" · "),
        "terminal" => join(list(&t["term"]).iter().map(|line| match text(&line[0]) {
            "gap" => "<div class=\"l-gap\"> </div>".into(),
            kind => format!("<div class=\"l-{kind}\">{}</div>", command(line)),
        })),
        "transcript" => list(&t["term"]).iter().map(|line| command(line).trim().to_owned()).collect::<Vec<_>>().join("\n"),
        "agents" => join(list(&icons["agents"]).iter().map(|agent| {
            format!("<span class=\"agent\">{}{}<small>{}</small></span>", text(&agent[2]), text(&agent[0]), text(&agent[1]))
        })),
        "pcards" => join(list(&t["p_cards"]).iter().map(|card| {
            let ours = card[2] == true;
            let icon = text(&icons[if ours { "check" } else { "cross" }]);
            let items = join(list(&card[3]).iter().map(|item| format!("<li>{icon}<span>{}</span></li>", text(item))));
            format!("<div class=\"card reveal{}\"><span class=\"tag\">{}</span><h3>{}</h3><ul class=\"list\">{items}</ul></div>",
                    if ours { " hi" } else { "" }, text(&card[0]), text(&card[1]))
        })),
        "steps" => join(list(&t["s_steps"]).iter().enumerate().map(|(index, step)| {
            let shown = match step[1].as_str() {
                Some(quote) if !quote.starts_with("pcdd") => format!("<div class=\"box quote\">{quote}</div>"),
                line => format!("<code class=\"box\"><span class=\"p\">$ </span>{}</code>", line.unwrap_or(INSTALL)),
            };
            format!("<li class=\"card step reveal\"><span class=\"num\">{}</span><h3>{}</h3>{shown}<p>{}</p></li>",
                    index + 1, text(&step[0]), text(&step[2]))
        })),
        "feats" => join(list(&icons["features"]).iter().zip(list(&t["y_feats"])).map(|(icon, feature)| {
            format!("<div class=\"card feat reveal\"><svg aria-hidden=\"true\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" \
                     stroke=\"#C8F560\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</svg><h3>{}</h3><p>{}</p></div>",
                    text(icon), text(&feature[0]), text(&feature[1]))
        })),
        name => match (name.strip_suffix("_head"), name.split_once('.')) {
            (Some(section), _) => head(t, section),
            (_, Some((name, index))) => text(&t[name][index.parse::<usize>().expect("a position")]).into(),
            _ => t[name].as_str().unwrap_or_else(|| panic!("the template names {name}")).into(),
        },
    })
}

/// Each generated file, relative to site/, and its content.
pub fn pages() -> [(&'static str, String); 3] {
    let [english, spanish] = strings();
    let icons: Value = serde_json::from_str(include_str!("icons.json")).expect("valid icons");
    let not_found = fill(include_str!("not_found.html"), |name| match name {
        "css" => versioned("site.css"),
        name => text(&icons[name]).into(),
    });
    [("index.html", page(&english)), ("es/index.html", page(&spanish)), ("404.html", not_found)]
}

#[allow(dead_code)] // The tests use the rest as a module.
fn main() {
    let check = std::env::args().any(|argument| argument == "--check");
    let mut stale = Vec::new();
    for (name, html) in pages() {
        let path = site().join(name);
        if !check {
            std::fs::write(path, html).expect("the page is written");
        } else if std::fs::read_to_string(path).ok() != Some(html) {
            stale.push(name);
        }
    }
    if !stale.is_empty() {
        println!("Out of date, run cargo run --release --example build_site: {}", stale.join(", "));
        std::process::exit(1);
    }
}
