//! End-of-day loose ends: work in your git repos that only exists on this PC. Uncommitted changes,
//! commits not pushed yet, branches that were never pushed, stashes. The buddy mentions them at
//! wrap-up time so nothing is stranded overnight.
//!
//! Which repos: the folders your recent Claude Code sessions worked in (each session log records its
//! `cwd`), plus any folders you add in Settings (a repo itself, or a folder of repos). Only git's
//! own read-only commands run (status, for-each-ref, stash list); nothing is changed or sent.
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Claude Code sessions younger than this point at repos worth checking.
const RECENT: Duration = Duration::from_secs(14 * 24 * 3600);

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Repo {
    pub path: String,
    pub name: String,
    pub branch: String,
    /// files changed, staged or untracked
    pub dirty: u32,
    /// commits on the current branch not on its upstream
    pub ahead: u32,
    /// the current branch has commits but no upstream at all (never pushed)
    pub unpushed_branch: bool,
    /// other local branches with commits their upstream doesn't have, or with no upstream
    pub other: Vec<String>,
    pub stashes: u32,
}

impl Repo {
    pub fn loose(&self) -> bool {
        self.dirty > 0 || self.ahead > 0 || self.unpushed_branch || !self.other.is_empty() || self.stashes > 0
    }
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=off", "--no-optional-locks"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The repo a folder belongs to (it, or the nearest parent with a .git).
fn repo_root(dir: &Path) -> Option<PathBuf> {
    let mut d = Some(dir);
    while let Some(p) = d {
        if p.join(".git").exists() {
            return Some(p.to_path_buf());
        }
        d = p.parent();
    }
    None
}

/// Repos in a folder you added: the folder itself, or repos up to two levels down.
fn repos_under(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            repos_under(&e.path(), depth - 1, out);
        }
    }
}

/// Folders recent Claude Code sessions ran in (from the first lines of each session log).
pub fn claude_folders(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(home.join(".claude").join("projects")) else { return out };
    let now = SystemTime::now();
    for p in projects.flatten() {
        let Ok(files) = std::fs::read_dir(p.path()) else { continue };
        // the newest session log in each project folder is enough
        let newest = files
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "jsonl"))
            .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
            .max_by_key(|(t, _)| *t);
        let Some((modified, path)) = newest else { continue };
        if now.duration_since(modified).unwrap_or_default() > RECENT {
            continue;
        }
        if let Some(cwd) = first_cwd(&path) {
            out.push(cwd);
        }
    }
    out
}

fn first_cwd(path: &Path) -> Option<PathBuf> {
    use std::io::{BufRead, BufReader};
    let f = std::fs::File::open(path).ok()?;
    for line in BufReader::new(f).lines().take(60).map_while(Result::ok) {
        if !line.contains("\"cwd\"") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
            if let Some(c) = v.get("cwd").and_then(|c| c.as_str()) {
                return Some(PathBuf::from(c));
            }
        }
    }
    None
}

/// Every repo worth checking, each once.
pub fn candidates(home: &Path, extra: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = claude_folders(home).iter().filter_map(|d| repo_root(d)).collect();
    for f in extra {
        let p = Path::new(f.trim());
        if p.is_dir() {
            if let Some(r) = repo_root(p) {
                v.push(r);
            } else {
                repos_under(p, 2, &mut v);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| seen.insert(p.to_string_lossy().to_lowercase()));
    v
}

/// Check one repo with git's read-only commands.
pub fn check(dir: &Path) -> Option<Repo> {
    // porcelain v2: "# branch.head main", "# branch.upstream origin/main", "# branch.ab +2 -0", then one line per change
    let status = git(dir, &["status", "--porcelain=v2", "--branch", "--untracked-files=normal"])?;
    let mut r = Repo { path: dir.to_string_lossy().into_owned(), name: dir.file_name()?.to_string_lossy().into_owned(), ..Default::default() };
    let mut upstream = false;
    let mut has_commits = true;
    for line in status.lines() {
        if let Some(h) = line.strip_prefix("# branch.head ") {
            r.branch = h.to_string();
        } else if line.starts_with("# branch.upstream ") {
            upstream = true;
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            r.ahead = ab.split_whitespace().next().and_then(|a| a.trim_start_matches('+').parse().ok()).unwrap_or(0);
        } else if line.starts_with("# branch.oid (initial)") {
            has_commits = false;
        } else if !line.starts_with('#') && !line.is_empty() {
            r.dirty += 1;
        }
    }
    // a branch with no upstream only matters if it has commits no remote has (an old branch that
    // was merged into main and pushed that way isn't stranded work)
    let remotes = git(dir, &["remote"]).unwrap_or_default();
    let has_remote = !remotes.trim().is_empty();
    let local_only = |branch: &str| -> bool {
        git(dir, &["rev-list", "--count", &format!("refs/heads/{branch}"), "--not", "--remotes"])
            .and_then(|n| n.trim().parse::<u32>().ok())
            .is_some_and(|n| n > 0)
    };
    r.unpushed_branch = has_commits && !upstream && has_remote && r.branch != "(detached)" && local_only(&r.branch);
    // other branches: "name|[ahead 2]" / "name|" (no upstream) / "name|[gone]"
    if let Some(refs) = git(dir, &["for-each-ref", "--format=%(refname:short)|%(upstream)|%(upstream:track)", "refs/heads"]) {
        for l in refs.lines() {
            let mut it = l.splitn(3, '|');
            let (name, up, track) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
            if name.is_empty() || name == r.branch {
                continue;
            }
            if ((up.is_empty() || track.contains("gone")) && has_remote && local_only(name)) || track.contains("ahead") {
                r.other.push(name.to_string());
            }
        }
    }
    r.stashes = git(dir, &["stash", "list"]).map(|s| s.lines().count() as u32).unwrap_or(0);
    Some(r)
}

/// All repos with loose ends, most to tidy first. Checks run in parallel; a slow repo is skipped
/// after a few seconds rather than holding the rest up.
pub fn scan(home: &Path, extra: &[String]) -> Vec<Repo> {
    let (tx, rx) = std::sync::mpsc::channel();
    let dirs = candidates(home, extra);
    let n = dirs.len();
    for d in dirs {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(check(&d));
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    let mut out = Vec::new();
    for _ in 0..n {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(Some(r)) if r.loose() => out.push(r),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.dirty + r.ahead * 3 + r.other.len() as u32 * 2 + r.unpushed_branch as u32 * 3));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).creation_flags(CREATE_NO_WINDOW).output().unwrap().status.success();
        assert!(ok, "git {args:?}");
    }

    fn repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        sh(dir, &["init", "-q", "-b", "main"]);
        sh(dir, &["config", "user.email", "test@example.com"]);
        sh(dir, &["config", "user.name", "Test"]);
        sh(dir, &["config", "commit.gpgsign", "false"]);
    }

    fn commit(dir: &Path, file: &str) {
        std::fs::write(dir.join(file), file).unwrap();
        sh(dir, &["add", file]);
        sh(dir, &["commit", "-q", "-m", file]);
    }

    #[test]
    fn finds_every_kind_of_loose_end() {
        let root = std::env::temp_dir().join("deskbud-loose-test");
        let _ = std::fs::remove_dir_all(&root);
        let (remote, work) = (root.join("remote.git"), root.join("work"));
        std::fs::create_dir_all(&remote).unwrap();
        sh(&remote, &["init", "-q", "--bare", "-b", "main"]);
        repo(&work);
        commit(&work, "a.txt");
        sh(&work, &["remote", "add", "origin", remote.to_str().unwrap()]);
        sh(&work, &["push", "-q", "-u", "origin", "main"]);

        let r = check(&work).unwrap();
        assert!(!r.loose(), "all pushed and clean: {r:?}");
        assert_eq!(r.branch, "main");

        commit(&work, "b.txt"); // not pushed
        std::fs::write(work.join("a.txt"), "changed").unwrap(); // uncommitted
        std::fs::write(work.join("new.txt"), "x").unwrap(); // untracked
        let r = check(&work).unwrap();
        assert_eq!((r.ahead, r.dirty), (1, 2), "{r:?}");

        sh(&work, &["stash", "-q", "-u"]);
        sh(&work, &["switch", "-q", "-c", "idea"]);
        commit(&work, "c.txt"); // a branch never pushed
        let r = check(&work).unwrap();
        assert!(r.unpushed_branch && r.stashes == 1 && r.dirty == 0, "{r:?}");
        sh(&work, &["switch", "-q", "main"]);
        let r = check(&work).unwrap();
        assert_eq!(r.other, vec!["idea".to_string()], "{r:?}");
        // merge it into main and push main: the branch itself was never pushed, but nothing is stranded
        sh(&work, &["stash", "drop", "-q"]);
        sh(&work, &["merge", "-q", "--ff-only", "idea"]);
        sh(&work, &["push", "-q", "origin", "main"]);
        let r = check(&work).unwrap();
        assert!(!r.loose(), "merged and pushed via main: {r:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repo_without_a_remote_only_counts_uncommitted_work() {
        // a local-only project (no remote yet) shouldn't nag about "unpushed" forever
        let dir = std::env::temp_dir().join("deskbud-loose-local");
        let _ = std::fs::remove_dir_all(&dir);
        repo(&dir);
        commit(&dir, "a.txt");
        sh(&dir, &["switch", "-q", "-c", "side"]);
        let r = check(&dir).unwrap();
        assert!(!r.loose(), "{r:?}");
        std::fs::write(dir.join("a.txt"), "edit").unwrap();
        assert_eq!(check(&dir).unwrap().dirty, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_repos_from_claude_sessions_and_added_folders() {
        let home = std::env::temp_dir().join("deskbud-loose-home");
        let _ = std::fs::remove_dir_all(&home);
        let (a, b, inner) = (home.join("code").join("alpha"), home.join("code").join("group").join("beta"), home.join("code").join("alpha").join("src"));
        repo(&a);
        repo(&b);
        std::fs::create_dir_all(&inner).unwrap();
        // a Claude Code session that ran in a subfolder of alpha
        let proj = home.join(".claude").join("projects").join("x");
        std::fs::create_dir_all(&proj).unwrap();
        let line = serde_json::json!({ "type": "user", "cwd": inner.to_string_lossy() }).to_string();
        std::fs::write(proj.join("s.jsonl"), format!("{{\"type\":\"summary\"}}\n{line}\n")).unwrap();
        let c = candidates(&home, &[]);
        assert_eq!(c, vec![a.clone()], "the session's repo, found from a subfolder");
        let c = candidates(&home, &[home.join("code").to_string_lossy().into_owned()]);
        assert_eq!(c.len(), 2, "added folder: repos two levels down, alpha once: {c:?}");
        assert!(c.contains(&b));
        let _ = std::fs::remove_dir_all(&home);
    }
}

#[cfg(test)]
mod real {
    /// Your real repos (read-only): `cargo test --lib loose::real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scan_this_pc() {
        let home = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let t = std::time::Instant::now();
        println!("checked: {:?}", super::candidates(&home, &[]));
        for r in super::scan(&home, &[]) {
            println!("{} [{}]: dirty {} ahead {} unpushed_branch {} other {:?} stashes {}", r.name, r.branch, r.dirty, r.ahead, r.unpushed_branch, r.other, r.stashes);
        }
        println!("{:.1} s", t.elapsed().as_secs_f32());
    }
}
