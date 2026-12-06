use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::{sanitize_filename, unique_dest_path};
use crate::recent::home_dir;

pub fn staging_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        PathBuf::from(xdg).join("ledge").join("staging")
    } else {
        home_dir().join(".cache").join("ledge").join("staging")
    }
}

fn timestamp_tag() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn save_staged_png_bytes(bytes: &[u8]) -> io::Result<PathBuf> {
    let dir = staging_dir();
    fs::create_dir_all(&dir)?;
    let base = format!("image-{}.png", timestamp_tag());
    let dest = unique_dest_path(&dir, &base, |p| p.exists());
    fs::write(&dest, bytes)?;
    Ok(dest)
}

pub fn save_staged_text(text: &str) -> io::Result<(PathBuf, bool)> {
    let dir = staging_dir();
    fs::create_dir_all(&dir)?;
    let trimmed = text.trim();
    let is_url = (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.contains('\n')
        && !trimmed.contains(' ');
    let base = if is_url {
        let host = trimmed
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("link");
        format!("{}.url", sanitize_filename(host, "link"))
    } else {
        format!("clip-{}.txt", timestamp_tag())
    };
    let dest = unique_dest_path(&dir, &base, |p| p.exists());
    let contents = if is_url {
        format!("[InternetShortcut]\nURL={}\n", trimmed)
    } else {
        text.to_string()
    };
    fs::write(&dest, contents)?;
    Ok((dest, is_url))
}

/// Copies a file or directory safely into `dest_dir` without overwriting existing files.
pub fn copy_into_folder(src: &Path, dest_dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dest_dir)?;
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("dropped-file");
    let safe_name = sanitize_filename(name, "dropped-file");
    let dest = unique_dest_path(dest_dir, &safe_name, |p| p.exists());

    // Avoid copying a directory into itself.
    if src.is_dir() {
        let canon_src = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
        let canon_dest = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.to_path_buf());
        if canon_dest.starts_with(&canon_src) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cannot copy a folder into itself",
            ));
        }
        copy_dir_recursive(src, &dest)?;
    } else {
        fs::copy(src, &dest)?;
    }
    Ok(dest)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Removes a staged file if it lives inside our managed staging directory.
pub fn cleanup_staged_file(path: &Path) {
    let dir = staging_dir();
    if path.starts_with(&dir) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_into_folder_creates_unique_copy() {
        let base = std::env::temp_dir().join(format!("ledge-test-{}", timestamp_tag()));
        let src_dir = base.join("src");
        let dst_dir = base.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let src = src_dir.join("note.txt");
        fs::write(&src, "hello").unwrap();

        let first = copy_into_folder(&src, &dst_dir).unwrap();
        let second = copy_into_folder(&src, &dst_dir).unwrap();
        assert_eq!(first.file_name().unwrap(), "note.txt");
        assert_eq!(second.file_name().unwrap(), "note (2).txt");
        assert_eq!(fs::read_to_string(&second).unwrap(), "hello");

        let _ = fs::remove_dir_all(&base);
    }
}
