//! A design's versions, kept in git (gitoxide, no git install needed).
//!
//! A design lives in its own folder, and that folder is a git repository: every
//! agent turn ends in a commit, the History tab is the commit log, and restoring
//! a version is a new commit that brings its files back, so nothing is lost.
//! Ploceus's own data (`.ploceus/`: the chats) is ignored. It is a plain repository: `git log` and any remote work on it too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice;
use gix::objs::tree::EntryKind;

pub type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// What `.gitignore` says when Ploceus starts a repository.
const GITIGNORE: &str = "# Ploceus's own data (the chats).\n.ploceus/\n";

/// The trailer naming the agent that made a version.
pub const AGENT_TRAILER: &str = "Ploceus-Agent";
/// The trailer naming the chat an agent turn ran in.
pub const CHAT_TRAILER: &str = "Ploceus-Chat";
/// The trailer naming the version a restore brought back.
pub const RESTORED_TRAILER: &str = "Ploceus-Restored";

/// One commit, as History shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub id: String,
    /// The subject line.
    pub summary: String,
    /// The rest of the message, without trailers.
    pub body: String,
    pub author: String,
    pub email: String,
    /// Seconds since the epoch, and the author's UTC offset in seconds.
    pub time: i64,
    pub offset: i32,
    /// The agent that made it (`Ploceus-Agent:`), if any.
    pub agent: Option<String>,
    /// The version it restored (`Ploceus-Restored:`), if it was a restore.
    pub restored: Option<String>,
    /// The chat its agent turn ran in (`Ploceus-Chat:`).
    pub chat: Option<u64>,
    /// The first version (no parent).
    pub root: bool,
}

/// How a folder stands with git.
#[derive(Clone, Debug, PartialEq)]
pub enum Repo {
    /// The folder is a repository's top: Ploceus keeps its history.
    Own,
    /// The folder is inside another repository (whose top is given): Ploceus leaves it alone.
    Inside(PathBuf),
    /// No repository.
    None,
}

pub fn status(folder: &Path) -> Repo {
    match gix::discover(folder) {
        Ok(r) => match r.workdir() {
            Some(w) if same(w, folder) => Repo::Own,
            Some(w) => Repo::Inside(w.to_path_buf()),
            None => Repo::None,
        },
        Err(_) => Repo::None,
    }
}

fn same(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn open(folder: &Path) -> Result<gix::Repository> {
    let mut repo = gix::open(folder).map_err(err)?;
    let (name, email) = fallback_identity();
    repo.committer_or_set_fallback(name.as_str(), email.as_str()).map_err(err)?;
    if !matches!(repo.author(), Some(Ok(_))) {
        // (gix has no such call for the author, and a version needs both.)
        use gix::config::tree::gitoxide::Author;
        let mut config = repo.config_snapshot_mut();
        config.set_raw_value(&Author::NAME_FALLBACK, name.as_str()).map_err(err)?;
        config.set_raw_value(&Author::EMAIL_FALLBACK, email.as_str()).map_err(err)?;
        config.commit().map_err(err)?;
    }
    Ok(repo)
}

/// Who commits when git has no `user.name`: the account's name, at this machine.
fn fallback_identity() -> (String, String) {
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "ploceus".into());
    let host = std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()).ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into());
    (user.clone(), format!("{user}@{host}"))
}

/// The name versions made here are signed with (git's `user.name`, or the fallback).
pub fn identity(folder: &Path) -> (String, String) {
    match open(folder) {
        Ok(repo) => match repo.committer() {
            Some(Ok(s)) => (s.name.to_str_lossy().into_owned(), s.email.to_str_lossy().into_owned()),
            _ => fallback_identity(),
        },
        Err(_) => fallback_identity(),
    }
}

/// Start a repository in `folder` (made if needed) with a `.gitignore`, and with a
/// first version of whatever is there when `message` is given.
pub fn init(folder: &Path, message: Option<&str>) -> Result<()> {
    std::fs::create_dir_all(folder).map_err(err)?;
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, GITIGNORE).map_err(err)?;
    }
    if status(folder) != Repo::Own {
        gix::init(folder).map_err(err)?;
    }
    if let Some(m) = message {
        commit_all(folder, m)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- the folder's files

/// `.gitignore` at the folder's top, read simply: names and `*` globs, `/` to
/// anchor or to mean folders only, `!` to take one back.
struct Ignore {
    rules: Vec<(bool, bool, bool, String)>, // negated, dir only, anchored, pattern
}

impl Ignore {
    fn read(folder: &Path) -> Ignore {
        let text = std::fs::read_to_string(folder.join(".gitignore")).unwrap_or_default();
        let mut rules = vec![];
        for l in text.lines() {
            let l = l.trim_end();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let (neg, l) = l.strip_prefix('!').map_or((false, l), |r| (true, r));
            let (dir, l) = l.strip_suffix('/').map_or((false, l), |r| (true, r));
            let anchored = l.starts_with('/') || l.trim_start_matches('/').contains('/');
            rules.push((neg, dir, anchored, l.trim_start_matches('/').to_string()));
        }
        Ignore { rules }
    }

    fn ignored(&self, rel: &str, is_dir: bool) -> bool {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let mut out = false;
        for (neg, dir, anchored, pat) in &self.rules {
            if *dir && !is_dir {
                continue;
            }
            let hit = if *anchored { glob(pat, rel) } else { glob(pat, name) };
            if hit {
                out = !neg;
            }
        }
        out
    }
}

/// `*` and `?` (not across `/`).
fn glob(pat: &str, s: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], s) || (!s.is_empty() && s[0] != b'/' && go(p, &s[1..])),
            (Some(b'?'), Some(c)) if *c != b'/' => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(pat.as_bytes(), s.as_bytes())
}

/// Files bigger than this are left out of versions.
const MAX_FILE: u64 = 64 << 20;

/// Every file of the folder a version keeps: path (with `/`) → (contents' id, executable).
fn worktree(repo: &gix::Repository, folder: &Path) -> Result<BTreeMap<String, (gix::ObjectId, bool, PathBuf)>> {
    let ignore = Ignore::read(folder);
    let mut out = BTreeMap::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(folder.join(&rel)) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == ".git" {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let r = rel.join(&name);
            let key = r.to_string_lossy().replace('\\', "/");
            if ft.is_dir() {
                if !ignore.ignored(&key, true) {
                    stack.push(r);
                }
            } else if ft.is_file() && !ignore.ignored(&key, false) {
                let meta = e.metadata().map_err(err)?;
                if meta.len() > MAX_FILE {
                    continue;
                }
                let bytes = std::fs::read(e.path()).map_err(err)?;
                let id = gix::objs::compute_hash(repo.object_hash(), gix::objs::Kind::Blob, &bytes).map_err(err)?;
                #[cfg(unix)]
                let exec = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
                #[cfg(not(unix))]
                let exec = false;
                out.insert(key, (id, exec, e.path()));
            }
        }
    }
    Ok(out)
}

/// The files of commit `id`'s tree: path → blob id.
fn tree_files(repo: &gix::Repository, tree: gix::ObjectId) -> Result<BTreeMap<String, gix::ObjectId>> {
    let tree = repo.find_tree(tree).map_err(err)?;
    let mut rec = gix::traverse::tree::Recorder::default();
    tree.traverse().breadthfirst(&mut rec).map_err(err)?;
    Ok(rec
        .records
        .into_iter()
        .filter(|e| e.mode.is_blob() || e.mode.is_executable())
        .map(|e| (e.filepath.to_str_lossy().into_owned(), e.oid))
        .collect())
}

fn head_tree(repo: &gix::Repository) -> Option<gix::ObjectId> {
    repo.head_commit().ok().and_then(|c| c.tree_id().ok()).map(|t| t.detach())
}

/// The files that changed since the last version, by path.
pub fn changes(folder: &Path) -> Vec<String> {
    let Ok(repo) = gix::open(folder) else { return vec![] };
    let Ok(now) = worktree(&repo, folder) else { return vec![] };
    let then = head_tree(&repo).and_then(|t| tree_files(&repo, t).ok()).unwrap_or_default();
    let mut out: Vec<String> = now.iter().filter(|(k, (id, _, _))| then.get(*k) != Some(id)).map(|(k, _)| k.clone()).collect();
    out.extend(then.keys().filter(|k| !now.contains_key(*k)).cloned());
    out.sort();
    out
}

/// Save the folder as a new version (on the current branch); `None` when nothing changed.
pub fn commit_all(folder: &Path, message: &str) -> Result<Option<String>> {
    let repo = open(folder)?;
    let files = worktree(&repo, folder)?;
    let parent = repo.head_commit().ok();
    let parent_tree = parent.as_ref().and_then(|c| c.tree_id().ok()).map(|t| t.detach());
    if let Some(pt) = parent_tree
        && let Ok(then) = tree_files(&repo, pt)
        && then.len() == files.len()
        && files.iter().all(|(k, (id, _, _))| then.get(k) == Some(id))
    {
        return Ok(None);
    }
    let mut ed = repo.edit_tree(gix::ObjectId::empty_tree(repo.object_hash())).map_err(err)?;
    for (path, (_, exec, full)) in &files {
        let bytes = std::fs::read(full).map_err(err)?;
        let id = repo.write_blob(&bytes).map_err(err)?.detach();
        let kind = if *exec { EntryKind::BlobExecutable } else { EntryKind::Blob };
        ed.upsert(path.as_str(), kind, id).map_err(err)?;
    }
    let tree = ed.write().map_err(err)?.detach();
    let parents: Vec<gix::ObjectId> = parent.iter().map(|c| c.id).collect();
    let id = repo.commit("HEAD", message, tree, parents).map_err(err)?.detach();
    sync_index(&repo, tree);
    Ok(Some(id.to_string()))
}

/// Keep git's index on the new version, so `git status` in the folder reads clean.
fn sync_index(repo: &gix::Repository, tree: gix::ObjectId) {
    if let Ok(mut index) = repo.index_from_tree(&tree) {
        let _ = index.write(Default::default(), Default::default());
    }
}

/// The versions, newest first, along the first parents from HEAD.
pub fn log(folder: &Path, max: usize) -> Result<Vec<Version>> {
    let repo = gix::open(folder).map_err(err)?;
    let mut out = vec![];
    let Ok(mut c) = repo.head_commit() else { return Ok(out) };
    loop {
        let msg = c.message_raw_sloppy().to_str_lossy().into_owned();
        let (summary, body, trailers) = split_message(&msg);
        let author = c.author().map_err(err)?;
        let time = author.time().map_err(err)?;
        let parent = c.parent_ids().next().map(|p| p.detach());
        out.push(Version {
            id: c.id.to_string(),
            summary,
            body,
            author: author.name.to_str_lossy().trim().to_string(),
            email: author.email.to_str_lossy().trim().to_string(),
            time: time.seconds,
            offset: time.offset,
            agent: trailers.iter().find(|(k, _)| k == AGENT_TRAILER).map(|(_, v)| v.clone()),
            restored: trailers.iter().find(|(k, _)| k == RESTORED_TRAILER).map(|(_, v)| v.clone()),
            chat: trailers.iter().find(|(k, _)| k == CHAT_TRAILER).and_then(|(_, v)| v.parse().ok()),
            root: parent.is_none(),
        });
        let Some(p) = parent else { break };
        if out.len() >= max {
            break;
        }
        c = repo.find_commit(p).map_err(err)?;
    }
    Ok(out)
}

// ---------------------------------------------------------------- the origin

/// Where the design is shared: the `origin` remote's URL, if one is set.
pub fn origin(folder: &Path) -> Option<String> {
    let repo = gix::open(folder).ok()?;
    let url = repo.config_snapshot().string("remote.origin.url")?;
    let url = url.to_str_lossy().trim().to_string();
    (!url.is_empty()).then_some(url)
}

/// Set the `origin` remote to `url` (or remove it with `None`), editing only its
/// section of `.git/config`.
pub fn set_origin(folder: &Path, url: Option<&str>) -> Result<()> {
    let repo = gix::open(folder).map_err(err)?;
    let path = repo.git_dir().join("config");
    drop(repo);
    let text = std::fs::read_to_string(&path).map_err(err)?;
    // Drop the old `[remote "origin"]` section (up to the next section).
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            skipping = t.replace(char::is_whitespace, "") == "[remote\"origin\"]";
        }
        if !skipping {
            out += line;
            out.push('\n');
        }
    }
    if let Some(url) = url {
        let url = url.trim();
        if url.is_empty() || url.contains(['\n', '"']) {
            return Err("That isn't a repository address.".into());
        }
        out += &format!("[remote \"origin\"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n");
    }
    std::fs::write(&path, out).map_err(err)
}

/// A short name for an origin URL: `github.com/me/box` for
/// `git@github.com:me/box.git` or `https://github.com/me/box.git`.
pub fn origin_label(url: &str) -> String {
    let u = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let u = u.split_once("://").map_or(u, |(_, r)| r);
    let u = u.rsplit_once('@').map_or(u, |(_, r)| r);
    // scp-like `host:path`
    match u.split_once(':') {
        Some((host, path)) if !path.starts_with(|c: char| c.is_ascii_digit()) => format!("{host}/{path}"),
        _ => u.to_string(),
    }
}

/// Subject, body and `Key: value` trailers (the last paragraph, when it is all trailers).
fn split_message(msg: &str) -> (String, String, Vec<(String, String)>) {
    let msg = msg.trim();
    let (summary, rest) = msg.split_once('\n').unwrap_or((msg, ""));
    let rest = rest.trim();
    let mut paras: Vec<&str> = rest.split("\n\n").collect();
    let mut trailers = vec![];
    if let Some(last) = paras.last() {
        let parsed: Vec<(String, String)> = last
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(": ")?;
                (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| (k.to_string(), v.trim().to_string()))
            })
            .collect();
        if !parsed.is_empty() && parsed.len() == last.lines().count() {
            trailers = parsed;
            paras.pop();
        }
    }
    (summary.trim().to_string(), paras.join("\n\n").trim().to_string(), trailers)
}

/// A message: subject, body, and trailers.
pub fn message(summary: &str, body: &str, trailers: &[(&str, &str)]) -> String {
    let mut m = summary.trim().to_string();
    if !body.trim().is_empty() {
        m += "\n\n";
        m += body.trim();
    }
    if !trailers.is_empty() {
        m += "\n\n";
        m += &trailers.iter().map(|(k, v)| format!("{k}: {}", v.replace('\n', " "))).collect::<Vec<_>>().join("\n");
    }
    m + "\n"
}

/// Write version `id`'s files into `dest` (an empty or missing folder).
pub fn extract(folder: &Path, id: &str, dest: &Path) -> Result<()> {
    let repo = gix::open(folder).map_err(err)?;
    let c = repo.find_commit(gix::ObjectId::from_hex(id.as_bytes()).map_err(err)?).map_err(err)?;
    let files = tree_files(&repo, c.tree_id().map_err(err)?.detach())?;
    for (path, blob) in files {
        let to = dest.join(&path);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(err)?;
        }
        let data = repo.find_object(blob).map_err(err)?.detach().data;
        std::fs::write(to, data).map_err(err)?;
    }
    Ok(())
}

/// Make the folder's files `want`, where the current version has `have` (nothing else is touched).
fn put_files(repo: &gix::Repository, folder: &Path, have: &BTreeMap<String, gix::ObjectId>, want: &BTreeMap<String, gix::ObjectId>) -> Result<()> {
    for path in have.keys().filter(|p| !want.contains_key(*p)) {
        let _ = std::fs::remove_file(folder.join(path));
    }
    for (path, blob) in want {
        let to = folder.join(path);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(err)?;
        }
        let data = repo.find_object(*blob).map_err(err)?.detach().data;
        std::fs::write(to, data).map_err(err)?;
    }
    Ok(())
}

/// The branch the folder is on (none: on no branch), and every branch it has, by name.
pub fn branches(folder: &Path) -> (Option<String>, Vec<String>) {
    let Ok(repo) = gix::open(folder) else { return (None, vec![]) };
    let on = repo.head_name().ok().flatten().map(|n| n.shorten().to_str_lossy().into_owned());
    let mut all: Vec<String> = repo
        .references()
        .ok()
        .and_then(|r| r.local_branches().ok().map(|b| b.filter_map(|b| b.ok()).map(|b| b.name().shorten().to_str_lossy().into_owned()).collect()))
        .unwrap_or_default();
    all.sort();
    (on, all)
}

/// Put the folder on `branch`, its files those of the branch's newest version. Changes not yet
/// saved are saved first, on the branch left. Not to one without the file `needs`.
pub fn switch(folder: &Path, branch: &str, needs: Option<&Path>) -> Result<()> {
    use gix::refs::transaction::{Change, LogChange, PreviousValue, RefEdit, RefLog};
    let repo = open(folder)?;
    let name = format!("refs/heads/{branch}");
    let mut to = repo.find_reference(name.as_str()).map_err(err)?;
    let id = to.peel_to_id().map_err(err)?.detach();
    let tree = repo.find_commit(id).map_err(err)?.tree_id().map_err(err)?.detach();
    let want = tree_files(&repo, tree)?;
    if let Some(f) = needs
        && !want.contains_key(&f.to_string_lossy().replace('\\', "/"))
    {
        return Err(format!("it has no {}", f.display()));
    }
    commit_all(folder, &message("Save changes before switching branch", "", &[]))?;
    let have = head_tree(&repo).and_then(|t| tree_files(&repo, t).ok()).unwrap_or_default();
    put_files(&repo, folder, &have, &want)?;
    repo.edit_reference(RefEdit {
        change: Change::Update {
            log: LogChange { mode: RefLog::AndReference, force_create_reflog: false, message: format!("checkout: moving to {branch}").into() },
            expected: PreviousValue::Any,
            new: gix::refs::Target::Symbolic(name.as_str().try_into().map_err(err)?),
        },
        name: "HEAD".try_into().map_err(err)?,
        deref: false,
    })
    .map_err(err)?;
    sync_index(&repo, tree);
    Ok(())
}

/// Bring version `id`'s files back into the folder as a new version: files it
/// has are written, files the current version keeps and it lacks are removed
/// (nothing else is touched). Changes not yet saved are saved first.
pub fn restore(folder: &Path, id: &str, label: &str) -> Result<Option<String>> {
    commit_all(folder, &message("Save changes before restoring", "", &[]))?;
    let repo = gix::open(folder).map_err(err)?;
    let target = repo.find_commit(gix::ObjectId::from_hex(id.as_bytes()).map_err(err)?).map_err(err)?;
    let want = tree_files(&repo, target.tree_id().map_err(err)?.detach())?;
    let have = head_tree(&repo).and_then(|t| tree_files(&repo, t).ok()).unwrap_or_default();
    put_files(&repo, folder, &have, &want)?;
    drop(target);
    drop(repo);
    commit_all(folder, &message(&format!("Restore the version from {label}"), "", &[(RESTORED_TRAILER, id)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_round_trip() {
        let dir = std::env::temp_dir().join(format!("ploceus-vcs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".ploceus")).unwrap();
        std::fs::write(dir.join("box.weave"), "design box \"Box\"\n").unwrap();
        std::fs::write(dir.join(".ploceus/chats.json"), "[]").unwrap();
        init(&dir, Some("Start the design")).unwrap();
        assert_eq!(status(&dir), Repo::Own);
        assert!(changes(&dir).is_empty());
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        std::fs::write(dir.join("parts/lid.weave"), "part lid material PLA {}\n").unwrap();
        std::fs::write(dir.join("box.weave"), "design box \"Box\"\ninclude \"parts/lid.weave\"\n").unwrap();
        assert_eq!(changes(&dir), ["box.weave", "parts/lid.weave"]);
        let m = message("Add a lid", "Split the lid into its own file.", &[(AGENT_TRAILER, "Claude Sonnet 5.5")]);
        let second = commit_all(&dir, &m).unwrap().unwrap();
        assert_eq!(commit_all(&dir, "nothing").unwrap(), None);
        let log = log(&dir, 50).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].summary, "Add a lid");
        assert_eq!(log[0].body, "Split the lid into its own file.");
        assert_eq!(log[0].agent.as_deref(), Some("Claude Sonnet 5.5"));
        assert!(log[1].root && !log[0].root);
        // .ploceus/ stays out of versions.
        let out = dir.join(".ploceus/v");
        extract(&dir, &log[1].id, &out).unwrap();
        assert!(out.join("box.weave").exists() && !out.join("parts").exists() && !out.join(".ploceus").exists());
        // Restore the first version: the lid file goes, a new version says so.
        restore(&dir, &log[1].id, "3:00 PM").unwrap();
        assert!(!dir.join("parts/lid.weave").exists());
        assert_eq!(std::fs::read_to_string(dir.join("box.weave")).unwrap(), "design box \"Box\"\n");
        let log2 = super::log(&dir, 50).unwrap();
        assert_eq!(log2.len(), 3);
        assert_eq!(log2[0].restored.as_deref(), Some(log[1].id.as_str()));
        assert!(changes(&dir).is_empty());
        // `git` itself agrees, when it is installed.
        if let Ok(o) = std::process::Command::new("git").args(["status", "--porcelain"]).current_dir(&dir).output() {
            assert_eq!(String::from_utf8_lossy(&o.stdout), "", "git status");
        }
        let _ = second;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_branches_saves_and_swaps_the_files() {
        let dir = std::env::temp_dir().join(format!("ploceus-vcs-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, extra) = (dir.join("box.weave"), dir.join("lid.weave"));
        std::fs::write(&file, "one").unwrap();
        init(&dir, Some("Start the design")).unwrap();
        let (on, all) = branches(&dir);
        let first = on.unwrap();
        assert_eq!(all, [first.clone()]);
        // A second branch at the same version, then a change on the first that isn't saved.
        let head = log(&dir, 1).unwrap()[0].id.clone();
        std::fs::write(dir.join(".git/refs/heads/wide"), format!("{head}\n")).unwrap();
        std::fs::write(&file, "two").unwrap();
        std::fs::write(&extra, "lid").unwrap();
        switch(&dir, "wide", Some(Path::new("box.weave"))).unwrap();
        assert_eq!(branches(&dir), (Some("wide".into()), vec![first.clone(), "wide".into()]));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
        assert!(!extra.exists() && changes(&dir).is_empty());
        // A version saved here is this branch's alone, and going back brings the change back.
        std::fs::write(&file, "three").unwrap();
        commit_all(&dir, "Wider").unwrap().unwrap();
        switch(&dir, &first, None).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        assert!(extra.exists() && changes(&dir).is_empty());
        assert_eq!(log(&dir, 9).unwrap()[0].summary, "Save changes before switching branch");
        // Not to one without the design, or one that isn't there: nothing changes.
        assert!(switch(&dir, "wide", Some(Path::new("lid.weave"))).is_err());
        assert!(switch(&dir, "nope", None).is_err());
        assert_eq!(branches(&dir).0, Some(first));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn origin_round_trip() {
        let dir = std::env::temp_dir().join(format!("ploceus-vcs-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(&dir, None).unwrap();
        assert_eq!(origin(&dir), None);
        set_origin(&dir, Some("git@github.com:me/box.git")).unwrap();
        assert_eq!(origin(&dir).as_deref(), Some("git@github.com:me/box.git"));
        set_origin(&dir, Some("https://github.com/me/box2.git")).unwrap();
        assert_eq!(origin(&dir).as_deref(), Some("https://github.com/me/box2.git"));
        if let Ok(o) = std::process::Command::new("git").args(["remote", "-v"]).current_dir(&dir).output() {
            assert_eq!(String::from_utf8_lossy(&o.stdout).lines().count(), 2, "git sees one origin");
        }
        set_origin(&dir, None).unwrap();
        assert_eq!(origin(&dir), None);
        assert_eq!(origin_label("git@github.com:me/box.git"), "github.com/me/box");
        assert_eq!(origin_label("https://gitlab.com/a/b.git/"), "gitlab.com/a/b");
        assert_eq!(origin_label("ssh://git@host:2222/x/y"), "host:2222/x/y");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignore_rules() {
        assert!(glob("*.step", "a.step"));
        assert!(!glob("*.step", "a/b.step"));
        let ig = Ignore { rules: vec![(false, true, false, ".ploceus".into()), (false, false, false, "*.stl".into()), (true, false, false, "keep.stl".into())] };
        assert!(ig.ignored(".ploceus", true));
        assert!(!ig.ignored(".ploceus", false));
        assert!(ig.ignored("out/x.stl", false));
        assert!(!ig.ignored("keep.stl", false));
    }
}
