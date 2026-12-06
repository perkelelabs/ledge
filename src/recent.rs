use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::core::{classify_path, ItemKind, RecentFilter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentSource {
    Downloads,
    Desktop,
    Screenshots,
}

impl RecentSource {
    pub fn label(self) -> &'static str {
        match self {
            RecentSource::Downloads => "Downloads",
            RecentSource::Desktop => "Desktop",
            RecentSource::Screenshots => "Screenshots",
        }
    }

    pub fn matches_filter(self, filter: RecentFilter) -> bool {
        match filter {
            RecentFilter::All => true,
            RecentFilter::Downloads => self == RecentSource::Downloads,
            RecentFilter::Desktop => self == RecentSource::Desktop,
            RecentFilter::Screenshots => self == RecentSource::Screenshots,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub display_name: String,
    pub source: RecentSource,
    pub kind: ItemKind,
    pub size_bytes: Option<u64>,
    pub modified_secs: u64,
}

#[derive(Debug, Clone)]
pub struct QuickFolder {
    pub label: String,
    pub icon_name: &'static str,
    pub path: PathBuf,
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn default_quick_folders(home: &Path) -> Vec<QuickFolder> {
    let mut folders = Vec::new();
    let candidates = [
        ("Downloads", "folder-download-symbolic", home.join("Downloads")),
        ("Desktop", "user-desktop-symbolic", home.join("Desktop")),
        ("Projects", "folder-documents-symbolic", home.join("Projects")),
        ("Home", "user-home-symbolic", home.to_path_buf()),
    ];
    for (label, icon_name, path) in candidates {
        if path.is_dir() {
            folders.push(QuickFolder {
                label: label.to_string(),
                icon_name,
                path,
            });
        }
    }
    folders
}

pub fn default_recent_roots(home: &Path) -> Vec<(RecentSource, PathBuf)> {
    let mut roots = Vec::new();
    let candidates = [
        (RecentSource::Downloads, home.join("Downloads")),
        (RecentSource::Desktop, home.join("Desktop")),
        (
            RecentSource::Screenshots,
            home.join("Pictures").join("Screenshots"),
        ),
    ];
    for (source, path) in candidates {
        if path.is_dir() {
            roots.push((source, path));
        }
    }
    roots
}

pub fn scan_recent_entries(roots: &[(RecentSource, PathBuf)], max_total: usize) -> Vec<RecentEntry> {
    let mut entries = Vec::new();
    for (source, root) in roots {
        let Ok(read_dir) = fs::read_dir(root) else {
            continue;
        };
        for item in read_dir.flatten() {
            let path = item.path();
            let Some(name_os) = path.file_name() else {
                continue;
            };
            let name = name_os.to_string_lossy().to_string();
            if should_skip_filename(&name) {
                continue;
            }
            let Ok(meta) = item.metadata() else {
                continue;
            };
            let is_dir = meta.is_dir();
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            entries.push(RecentEntry {
                kind: classify_path(&path, is_dir),
                size_bytes: if is_dir { None } else { Some(meta.len()) },
                path,
                display_name: name,
                source: *source,
                modified_secs,
            });
        }
    }
    sort_and_limit_recent(entries, max_total)
}

pub fn should_skip_filename(name: &str) -> bool {
    name.starts_with('.')
        || name.ends_with(".part")
        || name.ends_with(".crdownload")
        || name.ends_with(".tmp")
}

pub fn sort_and_limit_recent(mut entries: Vec<RecentEntry>, limit: usize) -> Vec<RecentEntry> {
    entries.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });
    entries.truncate(limit);
    entries
}

pub fn filter_recent<'a>(
    entries: &'a [RecentEntry],
    filter: RecentFilter,
    limit: usize,
) -> Vec<&'a RecentEntry> {
    entries
        .iter()
        .filter(|e| e.source.matches_filter(filter))
        .take(limit)
        .collect()
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, source: RecentSource, mtime: u64) -> RecentEntry {
        RecentEntry {
            path: PathBuf::from(format!("/tmp/{}", name)),
            display_name: name.to_string(),
            source,
            kind: ItemKind::Other,
            size_bytes: Some(100),
            modified_secs: mtime,
        }
    }

    #[test]
    fn skips_hidden_and_partial_downloads() {
        assert!(should_skip_filename(".DS_Store"));
        assert!(should_skip_filename("video.mp4.part"));
        assert!(should_skip_filename("iso.crdownload"));
        assert!(!should_skip_filename("report.pdf"));
    }

    #[test]
    fn sorts_newest_first_and_filters_by_source() {
        let items = sort_and_limit_recent(
            vec![
                mk("old.pdf", RecentSource::Downloads, 100),
                mk("shot.png", RecentSource::Screenshots, 300),
                mk("deck.pdf", RecentSource::Desktop, 200),
            ],
            10,
        );
        assert_eq!(items[0].display_name, "shot.png");
        assert_eq!(items[1].display_name, "deck.pdf");
        assert_eq!(items[2].display_name, "old.pdf");

        let dl = filter_recent(&items, RecentFilter::Downloads, 5);
        assert_eq!(dl.len(), 1);
        assert_eq!(dl[0].display_name, "old.pdf");
    }
}
