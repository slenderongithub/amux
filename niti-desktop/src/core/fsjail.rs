//! The editor's file access, held to the project (niti-app/src/main/fsjail.ts): a path is only
//! readable or writable if it resolves (symlinks followed) to somewhere inside the project root.
//! The engine has no write route, so this is the one place the app writes into a project, and it
//! is the user doing it.

use anyhow::{Result, bail};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_EDIT_BYTES: u64 = 5 * 1024 * 1024;

fn inside(root: &Path, p: &Path) -> bool {
    p.starts_with(root)
}

/// The absolute path for `rel`. For a file that doesn't exist yet, its nearest existing parent
/// must resolve inside the root.
pub fn resolve_in_root(root: &Path, rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || Path::new(rel).is_absolute() || rel.contains('\0') {
        bail!("not a project path: {rel}");
    }
    if Path::new(rel).components().any(|c| matches!(c, Component::ParentDir)) {
        bail!("outside the project: {rel}");
    }
    let real_root = fs::canonicalize(root)?;
    let abs = real_root.join(rel);
    let mut probe = abs.clone();
    while !probe.exists() {
        match probe.parent() {
            Some(p) => probe = p.to_path_buf(),
            None => bail!("outside the project: {rel}"),
        }
    }
    let real = fs::canonicalize(&probe)?;
    if !inside(&real_root, &real) {
        bail!("outside the project (through a link): {rel}");
    }
    if abs.exists() && !inside(&real_root, &fs::canonicalize(&abs)?) {
        bail!("outside the project (through a link): {rel}");
    }
    Ok(abs)
}

fn mtime_ms(p: &Path) -> f64 {
    fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

pub struct Read {
    pub content: String,
    pub mtime_ms: f64,
}

pub fn read(root: &Path, rel: &str) -> Result<Read> {
    let abs = resolve_in_root(root, rel)?;
    let meta = fs::metadata(&abs)?;
    if !meta.is_file() {
        bail!("not a file: {rel}");
    }
    if meta.len() > MAX_EDIT_BYTES {
        bail!("too large to edit here ({} KB)", meta.len() / 1024);
    }
    let buf = fs::read(&abs)?;
    if buf.contains(&0) {
        bail!("binary file");
    }
    Ok(Read { content: String::from_utf8_lossy(&buf).into_owned(), mtime_ms: mtime_ms(&abs) })
}

pub enum Write {
    Ok { mtime_ms: f64 },
    Conflict { mtime_ms: f64 },
}

/// Writes atomically (temp file + rename). `expected` guards against overwriting a change made
/// since the file was loaded: an agent's edit, a formatter, another editor.
pub fn write(root: &Path, rel: &str, content: &str, expected: Option<f64>) -> Result<Write> {
    let abs = resolve_in_root(root, rel)?;
    if content.len() as u64 > MAX_EDIT_BYTES {
        bail!("too large to save here");
    }
    if let Some(exp) = expected
        && abs.exists() {
            let now = mtime_ms(&abs);
            if (now - exp).abs() > 1.0 {
                return Ok(Write::Conflict { mtime_ms: now });
            }
        }
    let dir = abs.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".{}.niti-save", crate::core::types::now_ms()));
    fs::write(&tmp, content)?;
    if let Ok(meta) = fs::metadata(&abs) {
        // The rename replaces the file: keep its mode (a script's +x).
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    fs::rename(&tmp, &abs)?;
    Ok(Write::Ok { mtime_ms: mtime_ms(&abs) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jail_holds() {
        let dir = std::env::temp_dir().join(format!("niti-jail-{}", crate::core::types::now_ms()));
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.ts"), "x").unwrap();
        assert!(read(&dir, "src/a.ts").is_ok());
        assert!(read(&dir, "../etc/passwd").is_err());
        assert!(read(&dir, "/etc/passwd").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", dir.join("out")).unwrap();
            assert!(read(&dir, "out/passwd").is_err());
        }
        let r = read(&dir, "src/a.ts").unwrap();
        assert!(matches!(write(&dir, "src/a.ts", "y", Some(r.mtime_ms)).unwrap(), Write::Ok { .. }));
        assert!(matches!(write(&dir, "src/a.ts", "z", Some(1.0)).unwrap(), Write::Conflict { .. }));
        assert!(write(&dir, "src/new.ts", "n", None).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
