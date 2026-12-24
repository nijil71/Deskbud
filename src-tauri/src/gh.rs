//! GitHub alerts: your pull requests (approved, changes requested, merged, checks failing), pull
//! requests waiting for your review, and checks on the main branch of the repos you work in here.
//!
//! Everything goes through the GitHub CLI (`gh`), signed in with your own account: Deskbud never
//! sees or stores a token. One GraphQL request every few minutes while it's on. Which repos: the
//! same ones as "loose ends" (recent Claude Code folders plus the folders you added) that have a
//! github.com remote. What changed since the last look is worked out in the UI (services/github.ts).
use serde::Serialize;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const MAX_REPOS: usize = 12;

pub fn gh_path() -> Option<PathBuf> {
    crate::convert::find_tool("gh.exe", "github.cli").or_else(|| {
        ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"].iter().find_map(|v| {
            let base = PathBuf::from(std::env::var_os(v)?);
            [base.join("GitHub CLI\\gh.exe"), base.join("Programs\\GitHub CLI\\gh.exe")].into_iter().find(|p| p.is_file())
        })
    })
}

/// Run gh with an optional request body on stdin; give up after `secs`. Returns (ok, stdout, stderr).
fn run(gh: &Path, args: &[&str], stdin: Option<&str>, secs: u64) -> Result<(bool, String, String), String> {
    let mut child = Command::new(gh)
        .args(args)
        // no colours, no prompts, no update notices in the output we parse
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start the GitHub CLI: {e}"))?;
    if let (Some(body), Some(mut w)) = (stdin, child.stdin.take()) {
        let _ = w.write_all(body.as_bytes());
    }
    // read both pipes on their own threads so a full pipe can't stall gh
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let to = std::thread::spawn(move || { let mut s = String::new(); let _ = out.read_to_string(&mut s); s });
    let te = std::thread::spawn(move || { let mut s = String::new(); let _ = err.read_to_string(&mut s); s });
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("GitHub didn't answer in time".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok((status.success(), to.join().unwrap_or_default(), te.join().unwrap_or_default()))
}

#[derive(Serialize, Debug, Default)]
pub struct GhStatus {
    /// the GitHub CLI is installed
    pub installed: bool,
    /// signed in as (empty: not signed in)
    pub login: String,
    /// what went wrong, in words, when there's no login
    pub error: String,
}

pub fn status() -> GhStatus {
    let Some(gh) = gh_path() else { return GhStatus::default() };
    match run(&gh, &["api", "user", "--jq", ".login"], None, 20) {
        Ok((true, out, _)) => GhStatus { installed: true, login: out.trim().to_string(), error: String::new() },
        Ok((false, _, err)) => GhStatus { installed: true, login: String::new(), error: friendly(&err) },
        Err(e) => GhStatus { installed: true, login: String::new(), error: e },
    }
}

fn friendly(err: &str) -> String {
    let e = err.trim();
    if e.contains("gh auth login") || e.contains("not logged") || e.contains("authentication") || e.contains("401") {
        "Not signed in to GitHub yet".into()
    } else if e.contains("dial tcp") || e.contains("no such host") || e.contains("connection") {
        "Can't reach GitHub (offline?)".into()
    } else {
        e.lines().last().unwrap_or("GitHub CLI error").chars().take(160).collect()
    }
}

/// Open a console window running GitHub's own sign-in (it opens the browser for you).
pub fn sign_in() -> Result<(), String> {
    let gh = gh_path().ok_or("The GitHub CLI isn't installed")?;
    Command::new(gh)
        .args(["auth", "login", "--hostname", "github.com", "--web", "--git-protocol", "https"])
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the GitHub sign-in: {e}"))
}

/// owner/name from a github.com remote URL (https, ssh or scp-style), else None.
pub fn parse_remote(url: &str) -> Option<(String, String)> {
    let u = url.trim();
    let rest = ["https://github.com/", "http://github.com/", "ssh://git@github.com/", "git@github.com:", "git://github.com/"]
        .iter()
        .find_map(|p| u.strip_prefix(p))
        .or_else(|| {
            // https://user@github.com/owner/name
            let i = u.find("@github.com/")?;
            u.starts_with("https://").then(|| &u[i + 12..])
        })?;
    let mut it = rest.trim_end_matches('/').trim_end_matches(".git").split('/');
    let (owner, name) = (it.next()?, it.next()?);
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (ok(owner) && ok(name) && it.next().is_none()).then(|| (owner.to_string(), name.to_string()))
}

fn origin(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["remote", "get-url", "origin"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The GitHub repos you work in on this PC (each once), from the loose-ends folders.
pub fn local_repos(home: &Path, folders: &[String]) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    crate::loose::candidates(home, folders)
        .iter()
        .filter_map(|d| parse_remote(&origin(d)?))
        .filter(|(o, n)| seen.insert(format!("{o}/{n}").to_lowercase()))
        .take(MAX_REPOS)
        .collect()
}

/// The GraphQL request: your PRs, PRs waiting for your review, and the default branch of each repo.
pub fn request(repos: &[(String, String)]) -> serde_json::Value {
    let mut vars = serde_json::Map::new();
    vars.insert("reviews".into(), "is:open is:pr review-requested:@me archived:false".into());
    let mut decl = vec!["$reviews: String!".to_string()];
    let mut parts = Vec::new();
    for (i, (o, n)) in repos.iter().enumerate() {
        decl.push(format!("$o{i}: String!, $n{i}: String!"));
        vars.insert(format!("o{i}"), o.clone().into());
        vars.insert(format!("n{i}"), n.clone().into());
        parts.push(format!("r{i}: repository(owner: $o{i}, name: $n{i}) {{ nameWithOwner defaultBranchRef {{ name target {{ ... on Commit {{ oid messageHeadline url author {{ user {{ login }} }} statusCheckRollup {{ state }} }} }} }} }}"));
    }
    let query = format!(
        "query({}) {{ viewer {{ login pullRequests(first: 20, states: [OPEN, MERGED], orderBy: {{field: UPDATED_AT, direction: DESC}}) {{ nodes {{ number title url state isDraft reviewDecision repository {{ nameWithOwner }} mergedBy {{ login }} latestReviews(last: 5) {{ nodes {{ state author {{ login }} }} }} commits(last: 1) {{ nodes {{ commit {{ oid statusCheckRollup {{ state }} }} }} }} }} }} }} reviews: search(query: $reviews, type: ISSUE, first: 20) {{ nodes {{ ... on PullRequest {{ number title url isDraft author {{ login }} repository {{ nameWithOwner }} }} }} }} {} }}",
        decl.join(", "),
        parts.join(" ")
    );
    serde_json::json!({ "query": query, "variables": vars })
}

/// One look at GitHub. Returns the response's `data` (a repo you can't see just comes back empty).
pub fn snapshot(home: &Path, folders: &[String]) -> Result<serde_json::Value, String> {
    let gh = gh_path().ok_or("The GitHub CLI isn't installed")?;
    let body = request(&local_repos(home, folders)).to_string();
    let (_ok, out, err) = run(&gh, &["api", "graphql", "--input", "-"], Some(&body), 45)?;
    // gh exits 1 when any part fails (say, a repo that was deleted), but still prints the rest
    let v: serde_json::Value = serde_json::from_str(&out).map_err(|_| friendly(&err))?;
    match v.get("data") {
        Some(d) if !d.is_null() => Ok(d.clone()),
        _ => Err(v.pointer("/errors/0/message").and_then(|m| m.as_str()).map(String::from).unwrap_or_else(|| friendly(&err))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_github_remotes_of_every_shape() {
        let want = Some(("nijil71".to_string(), "Deskbud".to_string()));
        assert_eq!(parse_remote("https://github.com/nijil71/Deskbud.git"), want);
        assert_eq!(parse_remote("https://github.com/nijil71/Deskbud"), want);
        assert_eq!(parse_remote("git@github.com:nijil71/Deskbud.git\n"), want);
        assert_eq!(parse_remote("ssh://git@github.com/nijil71/Deskbud.git"), want);
        assert_eq!(parse_remote("https://someone@github.com/nijil71/Deskbud.git"), want);
        assert_eq!(parse_remote("https://gitlab.com/nijil71/Deskbud.git"), None);
        assert_eq!(parse_remote("https://github.com/nijil71"), None);
        assert_eq!(parse_remote("https://github.com/a/b/c"), None);
        assert_eq!(parse_remote("https://github.com/a\"x/b"), None, "only safe characters");
    }

    #[test]
    fn asks_for_each_repo_through_variables() {
        let r = request(&[("o".into(), "n".into()), ("p".into(), "q".into())]);
        let q = r["query"].as_str().unwrap();
        assert!(q.starts_with("query($reviews: String!, $o0: String!, $n0: String!, $o1: String!, $n1: String!)"), "{q}");
        assert!(q.contains("r1: repository(owner: $o1, name: $n1)"));
        assert_eq!(r["variables"]["n1"], "q");
        // no repos: still a valid query
        assert!(request(&[]).to_string().contains("query($reviews: String!)"));
    }

    #[test]
    fn friendly_errors() {
        assert_eq!(friendly("To get started with GitHub CLI, please run:  gh auth login"), "Not signed in to GitHub yet");
        assert_eq!(friendly("error connecting to api.github.com\ndial tcp: lookup api.github.com: no such host"), "Can't reach GitHub (offline?)");
    }

    #[test]
    #[ignore]
    fn print_this_pc() {
        let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        println!("{:?}", status());
        println!("{:?}", local_repos(&home, &[]));
        println!("{:?}", snapshot(&home, &[]).map(|v| v.to_string()));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("friendly", |t| { let _ = friendly(t); }),
            ("parse_remote", |t| { let _ = parse_remote(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
