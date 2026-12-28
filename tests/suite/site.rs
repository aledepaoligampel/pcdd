//! The static site: generated pages, what they load, the installer and the function that reads the stars.
use crate::support::*;
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use std::process::{Command, Stdio};

#[path = "../../examples/build_site/main.rs"]
mod build_site;

const PAGES: [(&str, &str, &str); 2] = [("en", "index.html", "https://pcdd.dev/"), ("es", "es/index.html", "https://pcdd.dev/es/")];

fn read(name: &str) -> String {
    fs::read_to_string(source("site").join(name)).unwrap()
}

/// Each opening tag of a page, and its attributes as they are written.
fn tags(html: &str) -> Vec<(String, String)> {
    let tag = Regex::new(r#"<([a-z][a-z0-9]*)((?:\s+[^\s=>"]+(?:="[^"]*")?)*)\s*/?>"#).unwrap();
    tag.captures_iter(html).map(|found| (found[1].to_owned(), found[2].to_owned())).collect()
}

fn attribute(attributes: &str, name: &str) -> Option<String> {
    let (_, rest) = attributes.split_once(&format!(" {name}=\""))?;
    Some(rest.split_once('"')?.0.to_owned())
}

#[test]
fn the_committed_pages_come_from_the_current_template() {
    for (name, html) in build_site::pages() {
        assert!(read(name) == html, "{name} is out of date: cargo run --release --example build_site");
    }
}

#[test]
fn both_languages_have_the_same_structure_and_their_own_metadata() {
    let shape = |name: &str| -> Vec<(String, Option<String>)> {
        tags(&read(name)).into_iter().filter(|(tag, _)| !["a", "span", "em", "b"].contains(&&**tag))
            .map(|(tag, attributes)| (tag, attribute(&attributes, "id"))).collect()
    };
    let count = |name: &str, wanted: &str| shape(name).iter().filter(|(tag, _)| tag == wanted).count();
    let ids = |name: &str| shape(name).into_iter().filter_map(|(_, id)| id).collect::<Vec<_>>();
    assert!(!ids("index.html").is_empty());
    assert_eq!(ids("index.html"), ids("es/index.html"));
    for tag in ["section", "h1", "h2", "h3", "li", "button", "figure", "code", "svg"] {
        assert_eq!(count("index.html", tag), count("es/index.html", tag), "{tag}");
    }
    for (lang, name, url) in PAGES {
        let html = read(name);
        for part in [&*format!("<html lang=\"{lang}\">"), "hreflang=\"en\" href=\"https://pcdd.dev/\"",
                     "hreflang=\"es\" href=\"https://pcdd.dev/es/\"", "hreflang=\"x-default\"",
                     &format!("<link rel=\"canonical\" href=\"{url}\">"),
                     "<meta property=\"og:image\" content=\"https://pcdd.dev/og.png\">",
                     "<meta name=\"twitter:card\" content=\"summary_large_image\">",
                     "<span>irm https://pcdd.dev/install.ps1 | iex</span>"] {
            assert!(html.contains(part), "{name}: {part}");
        }
        let (_, data) = html.split_once("<script type=\"application/ld+json\">").unwrap();
        let data: Value = serde_json::from_str(data.split_once("</script>").unwrap().0).unwrap();
        assert_eq!(json!([data["@type"], data["inLanguage"], data["softwareVersion"]]), json!(["SoftwareApplication", lang, VERSION]));
    }
    let image = fs::read(source("site/og.png")).unwrap();
    assert_eq!(image[16..24], [1200u32.to_be_bytes(), 630u32.to_be_bytes()].concat());
}

#[test]
fn the_pages_work_under_their_strict_security_policy() {
    let headers = read("_headers");
    // Cloudflare Web Analytics injects its beacon; it is the only third party allowed.
    for part in ["script-src 'self' https://static.cloudflareinsights.com;", "connect-src 'self' https://cloudflareinsights.com;",
                 "style-src 'self';", "Strict-Transport-Security: max-age=31536000; includeSubDomains", "Cross-Origin-Opener-Policy: same-origin"] {
        assert!(headers.contains(part), "{part}");
    }
    assert!(!headers.contains("api.github.com") && !read("assets/site.js").contains("api.github.com"));
    assert!(read("assets/site.js").contains("fetch('/api/stars')"));
    let event = Regex::new(r"\son[a-z]+=").unwrap();
    for name in ["index.html", "es/index.html", "404.html"] {
        for (tag, attributes) in tags(&read(name)) {
            assert!(attribute(&attributes, "style").is_none() && !event.is_match(&attributes), "{name}: {tag}{attributes}");
            assert_ne!(tag, "img", "{name}");
            let (rel, kind) = (attribute(&attributes, "rel").unwrap_or_default(), attribute(&attributes, "type").unwrap_or_default());
            let loaded = match &*tag {
                "script" if kind != "application/ld+json" => Some("src"), // Without a source it would be inline.
                "link" if ["stylesheet", "preload", "icon"].contains(&&*rel) => Some("href"),
                _ => None,
            };
            if let Some(from) = loaded {
                assert!(attribute(&attributes, from).is_some_and(|url| url.starts_with('/')), "{name}: {tag}{attributes}");
            }
        }
    }
}

#[test]
fn css_and_js_carry_the_hash_of_their_content() {
    for (asset, pages) in [("site.css", &["index.html", "es/index.html", "404.html"][..]), ("site.js", &["index.html", "es/index.html"])] {
        let digest = sha256(&fs::read(source("site/assets").join(asset)).unwrap());
        for page in pages {
            assert!(read(page).contains(&format!("/assets/{asset}?v={}", &digest[..10])), "{page}: {asset}");
        }
    }
    assert!(read("assets/site.css").contains(".alt span{white-space:nowrap")); // A command is not cut in two lines.
}

#[test]
fn the_spanish_strings_are_translated() {
    let [english, spanish] = build_site::strings();
    let same: Vec<&String> = spanish.as_object().unwrap().iter().filter(|(key, value)| english[key.as_str()] == **value).map(|(key, _)| key).collect();
    assert_eq!(same, ["star", "x_names"]); // "Star" is GitHub's own label.
    for strings in [&english, &spanish] {
        for key in ["title", "description", "copy_label", "star_label", "group", "term_label", "c_doc_label", "home", "footer_label",
                    "copied_status", "copied", "works"] {
            assert!(!strings[key].as_str().unwrap().contains(['<', '>', '"', '&']), "{key} goes in an attribute");
        }
    }
}

#[test]
fn a_page_transfers_less_than_100_kb() {
    let packed = |name: &str| {
        let file = fs::File::open(source("site").join(name)).unwrap();
        Command::new("gzip").arg("-9c").stdin(file).stdout(Stdio::piped()).output().unwrap().stdout.len()
    };
    let fonts: u64 = fs::read_dir(source("site/assets/fonts")).unwrap().map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "woff2")).map(|path| fs::metadata(path).unwrap().len()).sum();
    let shared: usize = ["assets/site.css", "assets/site.js", "favicon.svg"].map(packed).iter().sum();
    for (_, name, _) in PAGES {
        let total = packed(name) + shared + fonts as usize;
        assert!(packed(name) > 0 && total < 100_000, "{name}: {total}");
    }
}

#[test]
fn crawlers_and_context7_get_their_files() {
    assert!(read("robots.txt").contains("Sitemap: https://pcdd.dev/sitemap.xml"));
    for (_, _, url) in PAGES {
        assert!(read("sitemap.xml").contains(&format!("<loc>{url}</loc>")));
    }
    assert!(read("404.html").contains("<meta name=\"robots\" content=\"noindex\">"));
    assert!(read("llms.txt").starts_with("# PCDD\n\n> "));
    for name in ["install.sh", "install.ps1"] {
        assert!(read("_headers").contains(&format!("\n/{name}\n  Content-Type: text/plain; charset=utf-8\n")));
        assert!(read(name).is_ascii(), "{name}: Windows PowerShell guesses the encoding");
    }
    let config: Value = serde_json::from_slice(&fs::read(source("context7.json")).unwrap()).unwrap();
    assert!(config["projectTitle"].as_str().unwrap().chars().count() <= 100);
    assert!(config["description"].as_str().unwrap().chars().count() <= 500);
}

/// What the installer finds: a home, the files of a release, and only the system's tools on PATH.
#[test]
fn the_installer_checks_what_it_downloads_and_leaves_one_copy() {
    let project = Project::empty();
    let (release, home) = (project.beside("release"), project.beside("home"));
    fs::create_dir(&release).unwrap();
    let machine = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    let system = if cfg!(target_os = "macos") { "apple-darwin" } else { "unknown-linux-musl" };
    let name = format!("pcdd-{machine}-{system}.tar.gz");
    let packed = Command::new("tar").arg("-czf").arg(release.join(&name)).arg("-C").arg(source(BIN).parent().unwrap()).arg("pcdd").status();
    assert!(packed.unwrap().success());
    let sum = |sum: &str| fs::write(release.join(format!("{name}.sha256")), format!("{sum}  {name}\n")).unwrap();
    let tool = home.join(".local/bin/pcdd");
    let install = || {
        let mut command = Command::new("sh");
        command.arg(source("site/install.sh")).env_clear().env("HOME", &home).env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("PCDD_DOWNLOAD_URL", format!("file://{}", release.display()));
        Ran::from(command.output().unwrap())
    };
    let left = || fs::read_dir(home.join(".local/bin")).map_or(0, |entries| entries.count());
    sum(&"0".repeat(64));
    let ran = install().expect(false);
    assert!(ran.err.contains("does not match") && left() == 0, "{}", ran.err);
    sum(&sha256(&fs::read(release.join(&name)).unwrap()));
    for _ in 0..2 {
        let ran = install().expect(true);
        assert!(ran.out.contains(&format!("done: {VERSION}")) && ran.out.contains("is not on your PATH yet"), "{}", ran.out);
        assert_eq!((fs::read(&tool).unwrap() == fs::read(BIN).unwrap(), left()), (true, 1));
    }
    // Another installer's link is not replaced.
    fs::remove_file(&tool).unwrap();
    std::os::unix::fs::symlink("/bin/ls", &tool).unwrap();
    assert!(install().expect(false).err.contains("pipx upgrade pcdd"));
    assert!(tool.is_symlink());
    fs::remove_file(&tool).unwrap();
    // What uv installed is upgraded with uv, wherever it left the program.
    let (asked, own) = (project.beside("asked"), project.beside("uv-bin"));
    fs::create_dir(&own).unwrap();
    std::os::unix::fs::symlink(BIN, own.join("pcdd")).unwrap();
    fs::write(home.join(".local/bin/uv"), format!("#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  'tool list') echo 'pcdd v0.9.0' ;;\n\
                                                   \x20 'tool dir --bin') echo '{}' ;;\nesac\n", asked.display(), own.display())).unwrap();
    chmod(&home.join(".local/bin/uv"), 0o755);
    install().expect(true);
    assert!(fs::read_to_string(asked).unwrap().contains("tool install --upgrade pcdd\n") && !tool.exists());
}

#[test]
fn the_stars_function_never_fails_and_caches() {
    let harness = r#"
const mod = await import(process.argv[1]);
const store = new Map();
globalThis.caches = { default: {
  match: async (req) => store.get(req.url),
  put: async (req, res) => { store.set(req.url, res); },
} };
const run = async (upstream) => {
  store.clear();
  let calls = 0;
  globalThis.fetch = async (url, init) => { calls += 1; return upstream(url, init); };
  const pending = [];
  const ctx = { request: new Request('https://pcdd.dev/api/stars?x=1'), env: {}, waitUntil: (p) => pending.push(p) };
  const first = await mod.onRequestGet(ctx);
  await Promise.all(pending);
  const second = await mod.onRequestGet(ctx);
  return { status: first.status, body: await first.json(), cache: first.headers.get('cache-control'),
           type: first.headers.get('content-type'), calls, cached: (await second.json()).stars };
};
const ok = await run(async (url, init) => new Response(JSON.stringify({ stargazers_count: 42 }),
  { status: url.startsWith('https://api.github.com/repos/aledepaoligampel/pcdd') && init.headers['User-Agent'] ? 200 : 500 }));
const limited = await run(async () => new Response('{}', { status: 403 }));
const down = await run(async () => { throw new Error('offline'); });
console.log(JSON.stringify({ ok, limited, down }));
"#;
    let url = format!("file://{}", source("functions/api/stars.js").display());
    let Ok(output) = Command::new("node").args(["--input-type=module", "-e", harness, &url]).output() else { return };
    let report = Ran::from(output).expect(true).json();
    let ok = &report["ok"];
    // The second request is served from the cache.
    assert_eq!(json!([ok["status"], ok["body"], ok["calls"], ok["cached"]]), json!([200, {"stars": 42}, 1, 42]));
    assert!(ok["cache"].as_str().unwrap().contains("max-age=3600") && ok["type"].as_str().unwrap().starts_with("application/json"));
    for case in ["limited", "down"] {
        assert_eq!(json!([report[case]["status"], report[case]["body"]]), json!([200, {"stars": null}]), "{case}");
        assert!(report[case]["cache"].as_str().unwrap().contains("max-age=300"), "{case}");
    }
}
