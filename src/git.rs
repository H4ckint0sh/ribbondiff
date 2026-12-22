//! Changed files of the repository in the current directory, and both versions of each.
use anyhow::{bail, Context, Result};
use std::path::PathBuf;
use std::process::Command;

pub struct ChangedFile {
    pub path: String,
    /// The name before a rename.
    pub old_path: String,
    pub status: char,
}

pub struct Repo {
    root: PathBuf,
    staged: bool,
}

/// The branch checked out in the current directory's repository.
pub fn branch() -> Option<String> {
    let out = git(None, &["branch", "--show-current"]).ok()?;
    Some(String::from_utf8_lossy(&out).trim().to_string()).filter(|b| !b.is_empty())
}

fn git(root: Option<&PathBuf>, args: &[&str]) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    if let Some(root) = root {
        cmd.arg("-C").arg(root);
    }
    let out = cmd.args(args).output().context("running git")?;
    if !out.status.success() {
        bail!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

impl Repo {
    pub fn open(staged: bool) -> Result<Repo> {
        let root = String::from_utf8(git(None, &["rev-parse", "--show-toplevel"])?)?;
        Ok(Repo { root: root.trim_end_matches('\n').into(), staged })
    }

    /// Staged: HEAD against the index. Otherwise HEAD against the working tree.
    pub fn changed_files(&self) -> Result<Vec<ChangedFile>> {
        let out = git(Some(&self.root), &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        Ok(parse_status(&String::from_utf8_lossy(&out), self.staged))
    }

    pub fn versions(&self, f: &ChangedFile) -> (Vec<u8>, Vec<u8>) {
        // a missing version (new or deleted file, no commit yet) is empty
        let show = |spec: String| git(Some(&self.root), &["show", &spec]).unwrap_or_default();
        let old = show(format!("HEAD:{}", f.old_path));
        let new = if self.staged { show(format!(":{}", f.path)) } else { std::fs::read(self.root.join(&f.path)).unwrap_or_default() };
        (old, new)
    }
}

fn parse_status(out: &str, staged: bool) -> Vec<ChangedFile> {
    let mut files = Vec::new();
    let mut entries = out.split('\0');
    while let Some(e) = entries.next() {
        let (Some(xy), Some(path)) = (e.get(..2), e.get(3..)) else { continue };
        let (x, y) = (xy.as_bytes()[0] as char, xy.as_bytes()[1] as char);
        let renamed = matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C');
        let old_path = if renamed { entries.next().unwrap_or(path) } else { path };
        if staged && matches!(x, ' ' | '?') {
            continue;
        }
        files.push(ChangedFile { path: path.into(), old_path: old_path.into(), status: if staged || y == ' ' { x } else { y } });
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_status_with_renames_and_odd_names() {
        let s = " M a b.txt\0R  new.rs\0old.rs\0?? n\u{e4}\0MM both\0";
        let all: Vec<_> = parse_status(s, false).into_iter().map(|f| (f.status, f.path, f.old_path)).collect();
        let e = |c, p: &str, o: &str| (c, p.to_string(), o.to_string());
        assert_eq!(all, [e('M', "a b.txt", "a b.txt"), e('R', "new.rs", "old.rs"), e('?', "n\u{e4}", "n\u{e4}"), e('M', "both", "both")]);
        assert_eq!(parse_status(s, true).iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["new.rs", "both"]);
    }
}
