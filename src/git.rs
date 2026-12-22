//! Thin git integration: list changed files, show a file's diff content
//! (old vs new text) so the viewer can render side-by-side.

use std::process::Command;

pub struct ChangedFile {
    pub path: String,
    pub status: char,
}

pub fn changed_files(staged: bool) -> anyhow::Result<Vec<ChangedFile>> {
    let mut cmd = Command::new("git");
    cmd.args(["status", "--porcelain"]);
    if staged { cmd.args(["--staged"]); }
    // Actually --porcelain ignores --staged; parse status codes instead.
    let out = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=all"])
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut files = Vec::new();
    for line in text.lines() {
        if line.len() < 4 { continue; }
        let status = line.chars().next().unwrap_or(' ');
        let path = line[3..].trim().to_string();
        let is_staged_only = status != ' ' && status != '?';
        if staged != is_staged_only && staged { continue; }
        files.push(ChangedFile { path, status });
    }
    Ok(files)
}

/// Return (old_content, new_content) for a working-tree file:
/// old = HEAD version, new = working tree version.
pub fn file_diff_pair(path: &str) -> anyhow::Result<(String, String)> {
    let head = Command::new("git")
        .args(["show", &format!("HEAD:{}", path)])
        .output()?;
    let old = if head.status.success() {
        String::from_utf8_lossy(&head.stdout).to_string()
    } else {
        String::new()
    };
    let new = std::fs::read_to_string(path).unwrap_or_default();
    Ok((old, new))
}

/// Return (old, new) for a staged file: HEAD vs index.
pub fn staged_diff_pair(path: &str) -> anyhow::Result<(String, String)> {
    let head = Command::new("git")
        .args(["show", &format!("HEAD:{}", path)]).output()?;
    let idx = Command::new("git")
        .args(["show", &format!(":{}", path)]).output()?;
    Ok((
        String::from_utf8_lossy(&head.stdout).to_string(),
        String::from_utf8_lossy(&idx.stdout).to_string(),
    ))
}
