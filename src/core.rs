use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    DragAuto,
    HoverAuto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Hidden,
    Visible { trigger: Trigger, pinned: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentFilter {
    All,
    Downloads,
    Desktop,
    Screenshots,
}

impl RecentFilter {
    pub fn label(self) -> &'static str {
        match self {
            RecentFilter::All => "All",
            RecentFilter::Downloads => "Downloads",
            RecentFilter::Desktop => "Desktop",
            RecentFilter::Screenshots => "Shots",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Image,
    Document,
    Archive,
    Video,
    Audio,
    Folder,
    Text,
    Url,
    Other,
}

impl ItemKind {
    pub fn icon_name(self) -> &'static str {
        match self {
            ItemKind::Image => "image-x-generic-symbolic",
            ItemKind::Document => "x-office-document-symbolic",
            ItemKind::Archive => "package-x-generic-symbolic",
            ItemKind::Video => "video-x-generic-symbolic",
            ItemKind::Audio => "audio-x-generic-symbolic",
            ItemKind::Folder => "folder-symbolic",
            ItemKind::Text => "text-x-generic-symbolic",
            ItemKind::Url => "web-browser-symbolic",
            ItemKind::Other => "text-x-generic-symbolic",
        }
    }

    pub fn is_image(self) -> bool {
        matches!(self, ItemKind::Image)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: String,
    pub app_name: String,
    pub icon_name: String,
    pub title: String,
    pub body: String,
    pub timestamp_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfItem {
    pub id: u64,
    pub path: PathBuf,
    pub display_name: String,
    pub subtitle: String,
    pub kind: ItemKind,
    pub is_staged: bool,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InternalDragSource {
    Shelf(Vec<u64>),
    Recent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    ToggleRequested,
    ShowRequested,
    HideRequested,
    PinToggled,
    ExternalDragStarted,
    ExternalDragEnded,
    HoverEntered,
    HoverLeft,
    InternalDragStarted(InternalDragSource),
    InternalDragLeftWindow,
    InternalDragEnded { succeeded: bool },
    PointerEntered,
    PointerLeft,
    AutoHideTimerFired,
    ItemDroppedOnShelf {
        path: PathBuf,
        display_name: String,
        kind: ItemKind,
        is_staged: bool,
        size_bytes: Option<u64>,
    },
    DroppedOnQuickFolder {
        folder_label: String,
        count: usize,
    },
    ItemRemoved(u64),
    ShelfCleared,
    UndoRequested,
    FilterSelected(RecentFilter),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    ShowWindow { focus: bool },
    HideWindow,
    TuckWindowForDrag,
    RestoreWindowInput,
    ScheduleAutoHide { delay_ms: u32 },
    CancelAutoHide,
    RefreshRecent,
    Render,
    ShowToast(String),
    NotifyItemCount(usize),
    NotifyInternalDrag(bool),
    NotifyPinned(bool),
    CleanupStagedFiles(Vec<PathBuf>),
}

pub const MAX_UNDO_HISTORY: usize = 10;
pub const UNUSED_DRAG_HIDE_MS: u32 = 100;
pub const POINTER_LEAVE_HIDE_MS: u32 = 280;
pub const HOVER_GRACE_HIDE_MS: u32 = 380;
pub const FOLDER_DROP_HIDE_MS: u32 = 1400;

#[derive(Debug, Clone)]
pub struct ShelfState {
    pub visibility: Visibility,
    pub items: Vec<ShelfItem>,
    pub undo_stack: Vec<Vec<ShelfItem>>,
    pub filter: RecentFilter,
    pub external_drag_active: bool,
    pub internal_drag_active: bool,
    pub internal_drag_source: Option<InternalDragSource>,
    pub internal_drag_left_window: bool,
    pub internal_drag_dropped_on_self: bool,
    pub internal_drag_dropped_on_folder: bool,
    pub pointer_inside: bool,
    pub dropped_on_shelf_during_current_drag: bool,
    pub dropped_on_folder_during_current_drag: bool,
    next_id: u64,
}

impl Default for ShelfState {
    fn default() -> Self {
        Self::new()
    }
}

impl ShelfState {
    pub fn new() -> Self {
        Self {
            visibility: Visibility::Hidden,
            items: Vec::new(),
            undo_stack: Vec::new(),
            filter: RecentFilter::All,
            external_drag_active: false,
            internal_drag_active: false,
            internal_drag_source: None,
            internal_drag_left_window: false,
            internal_drag_dropped_on_self: false,
            internal_drag_dropped_on_folder: false,
            pointer_inside: false,
            dropped_on_shelf_during_current_drag: false,
            dropped_on_folder_during_current_drag: false,
            next_id: 1,
        }
    }

    pub fn is_visible(&self) -> bool {
        !matches!(self.visibility, Visibility::Hidden)
    }

    pub fn is_drag_auto(&self) -> bool {
        matches!(
            self.visibility,
            Visibility::Visible {
                trigger: Trigger::DragAuto,
                ..
            }
        )
    }

    pub fn is_pinned(&self) -> bool {
        matches!(self.visibility, Visibility::Visible { pinned: true, .. })
    }

    pub fn is_dragging_from_shelf(&self) -> bool {
        self.internal_drag_active
            && matches!(self.internal_drag_source, Some(InternalDragSource::Shelf(_)))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn undo_tooltip(&self) -> Option<String> {
        let batch = self.undo_stack.last()?;
        if batch.len() == 1 {
            Some(format!("Restore \"{}\" (Ctrl+Z)", batch[0].display_name))
        } else {
            Some(format!("Restore {} items (Ctrl+Z)", batch.len()))
        }
    }

    fn push_undo_batch(&mut self, removed: Vec<ShelfItem>) -> Vec<PathBuf> {
        if removed.is_empty() {
            return Vec::new();
        }
        self.undo_stack.push(removed);
        let mut evicted_staged = Vec::new();
        while self.undo_stack.len() > MAX_UNDO_HISTORY {
            let evicted = self.undo_stack.remove(0);
            for item in evicted {
                if item.is_staged && !self.is_path_referenced(&item.path) {
                    evicted_staged.push(item.path);
                }
            }
        }
        evicted_staged
    }

    fn is_path_referenced(&self, path: &Path) -> bool {
        self.items.iter().any(|i| i.path == path)
            || self
                .undo_stack
                .iter()
                .any(|batch| batch.iter().any(|i| i.path == path))
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            Event::ToggleRequested => {
                if self.is_visible() {
                    self.visibility = Visibility::Hidden;
                    self.pointer_inside = false;
                    effects.push(Effect::CancelAutoHide);
                    effects.push(Effect::NotifyPinned(false));
                    effects.push(Effect::HideWindow);
                } else {
                    self.visibility = Visibility::Visible {
                        trigger: Trigger::Manual,
                        pinned: false,
                    };
                    effects.push(Effect::CancelAutoHide);
                    effects.push(Effect::NotifyPinned(false));
                    effects.push(Effect::RefreshRecent);
                    effects.push(Effect::Render);
                    effects.push(Effect::ShowWindow { focus: true });
                }
            }
            Event::ShowRequested => {
                let pinned = self.is_pinned();
                self.visibility = Visibility::Visible {
                    trigger: Trigger::Manual,
                    pinned,
                };
                effects.push(Effect::CancelAutoHide);
                effects.push(Effect::NotifyPinned(pinned));
                effects.push(Effect::RefreshRecent);
                effects.push(Effect::Render);
                effects.push(Effect::ShowWindow { focus: true });
            }
            Event::HideRequested => {
                if self.is_visible() {
                    self.visibility = Visibility::Hidden;
                    self.pointer_inside = false;
                    effects.push(Effect::CancelAutoHide);
                    effects.push(Effect::NotifyPinned(false));
                    effects.push(Effect::HideWindow);
                }
            }
            Event::PinToggled => {
                if let Visibility::Visible { pinned, .. } = self.visibility {
                    let next_pinned = !pinned;
                    self.visibility = Visibility::Visible {
                        trigger: Trigger::Manual,
                        pinned: next_pinned,
                    };
                    effects.push(Effect::CancelAutoHide);
                    effects.push(Effect::NotifyPinned(next_pinned));
                    effects.push(Effect::Render);
                }
            }
            Event::ExternalDragStarted => {
                if self.internal_drag_active {
                    return effects;
                }
                self.external_drag_active = true;
                self.dropped_on_shelf_during_current_drag = false;
                self.dropped_on_folder_during_current_drag = false;
                effects.push(Effect::CancelAutoHide);
                if !self.is_visible() {
                    self.visibility = Visibility::Visible {
                        trigger: Trigger::DragAuto,
                        pinned: false,
                    };
                    effects.push(Effect::NotifyPinned(false));
                    effects.push(Effect::RefreshRecent);
                    effects.push(Effect::Render);
                    effects.push(Effect::ShowWindow { focus: false });
                }
            }
            Event::ExternalDragEnded => {
                if !self.external_drag_active {
                    return effects;
                }
                self.external_drag_active = false;
                if let Visibility::Visible {
                    trigger: Trigger::DragAuto | Trigger::HoverAuto,
                    pinned: false,
                } = self.visibility
                {
                    if self.dropped_on_shelf_during_current_drag && !self.items.is_empty() {
                        // User parked something on the shelf: keep it visible so they can
                        // switch apps/workspaces and drag it back out.
                        self.visibility = Visibility::Visible {
                            trigger: Trigger::Manual,
                            pinned: false,
                        };
                        effects.push(Effect::CancelAutoHide);
                        effects.push(Effect::Render);
                    } else if !self.pointer_inside {
                        let delay_ms = if self.dropped_on_folder_during_current_drag {
                            FOLDER_DROP_HIDE_MS
                        } else {
                            UNUSED_DRAG_HIDE_MS
                        };
                        effects.push(Effect::ScheduleAutoHide { delay_ms });
                    }
                }
            }
            Event::HoverEntered => {
                effects.push(Effect::CancelAutoHide);
                if !self.is_visible() {
                    self.visibility = Visibility::Visible {
                        trigger: Trigger::HoverAuto,
                        pinned: false,
                    };
                    effects.push(Effect::NotifyPinned(false));
                    effects.push(Effect::RefreshRecent);
                    effects.push(Effect::Render);
                    effects.push(Effect::ShowWindow { focus: false });
                }
            }
            Event::HoverLeft => {
                if let Visibility::Visible {
                    trigger: Trigger::HoverAuto,
                    pinned: false,
                } = self.visibility
                {
                    if !self.pointer_inside
                        && !self.external_drag_active
                        && !self.internal_drag_active
                    {
                        effects.push(Effect::ScheduleAutoHide {
                            delay_ms: HOVER_GRACE_HIDE_MS,
                        });
                    }
                }
            }
            Event::InternalDragStarted(source) => {
                self.internal_drag_active = true;
                self.internal_drag_source = Some(source);
                self.internal_drag_left_window = false;
                self.internal_drag_dropped_on_self = false;
                self.internal_drag_dropped_on_folder = false;
                effects.push(Effect::CancelAutoHide);
                effects.push(Effect::NotifyInternalDrag(true));
            }
            Event::InternalDragLeftWindow => {
                if self.internal_drag_active && self.is_visible() && !self.is_pinned() {
                    self.internal_drag_left_window = true;
                    effects.push(Effect::TuckWindowForDrag);
                }
            }
            Event::InternalDragEnded { succeeded } => {
                if !self.internal_drag_active {
                    return effects;
                }
                self.internal_drag_active = false;
                let source = self.internal_drag_source.take();
                let left_window = self.internal_drag_left_window;
                let dropped_on_self = self.internal_drag_dropped_on_self;
                let dropped_on_folder = self.internal_drag_dropped_on_folder;
                self.internal_drag_left_window = false;
                self.internal_drag_dropped_on_self = false;
                self.internal_drag_dropped_on_folder = false;
                effects.push(Effect::NotifyInternalDrag(false));

                // Empty dragged item(s) from the shelf when dropped into another app or quick folder.
                if succeeded && !dropped_on_self {
                    if let Some(InternalDragSource::Shelf(dragged_ids)) = source {
                        let removed: Vec<ShelfItem> = self
                            .items
                            .iter()
                            .filter(|i| dragged_ids.contains(&i.id))
                            .cloned()
                            .collect();
                        if !removed.is_empty() {
                            self.items.retain(|i| !dragged_ids.contains(&i.id));
                            let evicted = self.push_undo_batch(removed);
                            if !evicted.is_empty() {
                                effects.push(Effect::CleanupStagedFiles(evicted));
                            }
                            effects.push(Effect::NotifyItemCount(self.items.len()));
                            effects.push(Effect::Render);
                        }
                    }
                }

                if dropped_on_self {
                    if left_window {
                        effects.push(Effect::RestoreWindowInput);
                    }
                } else if dropped_on_folder {
                    if left_window {
                        effects.push(Effect::RestoreWindowInput);
                    }
                    if matches!(
                        self.visibility,
                        Visibility::Visible { pinned: false, .. }
                    ) {
                        self.visibility = Visibility::Visible {
                            trigger: Trigger::DragAuto,
                            pinned: false,
                        };
                        effects.push(Effect::ScheduleAutoHide {
                            delay_ms: FOLDER_DROP_HIDE_MS,
                        });
                    }
                } else if (succeeded || left_window) && !self.is_pinned() {
                    if self.is_visible() {
                        self.visibility = Visibility::Hidden;
                        self.pointer_inside = false;
                        effects.push(Effect::CancelAutoHide);
                        effects.push(Effect::NotifyPinned(false));
                        effects.push(Effect::HideWindow);
                    }
                } else if left_window {
                    effects.push(Effect::RestoreWindowInput);
                }

                // Flush any UI updates deferred while internal_drag_active was true.
                if self.is_visible() && !effects.contains(&Effect::Render) {
                    effects.push(Effect::Render);
                }
            }
            Event::PointerEntered => {
                self.pointer_inside = true;
                effects.push(Effect::CancelAutoHide);
            }
            Event::PointerLeft => {
                self.pointer_inside = false;
                if let Visibility::Visible {
                    trigger: Trigger::DragAuto | Trigger::HoverAuto,
                    pinned: false,
                } = self.visibility
                {
                    if !self.external_drag_active && !self.internal_drag_active {
                        effects.push(Effect::ScheduleAutoHide {
                            delay_ms: POINTER_LEAVE_HIDE_MS,
                        });
                    }
                }
            }
            Event::AutoHideTimerFired => {
                if let Visibility::Visible {
                    trigger: Trigger::DragAuto | Trigger::HoverAuto,
                    pinned: false,
                } = self.visibility
                {
                    if !self.external_drag_active
                        && !self.internal_drag_active
                        && !self.pointer_inside
                    {
                        self.visibility = Visibility::Hidden;
                        self.pointer_inside = false;
                        effects.push(Effect::NotifyPinned(false));
                        effects.push(Effect::HideWindow);
                    }
                }
            }
            Event::ItemDroppedOnShelf {
                path,
                display_name,
                kind,
                is_staged,
                size_bytes,
            } => {
                if self.is_dragging_from_shelf() {
                    return effects;
                }
                if self.internal_drag_active {
                    self.internal_drag_dropped_on_self = true;
                }
                self.dropped_on_shelf_during_current_drag = true;
                // Deduplicate by exact path: move existing item to top instead of duplicating.
                self.items.retain(|item| item.path != path);
                let subtitle = build_subtitle(&path, kind, size_bytes, is_staged);
                let id = self.next_id;
                self.next_id += 1;
                self.items.insert(
                    0,
                    ShelfItem {
                        id,
                        path,
                        display_name,
                        subtitle,
                        kind,
                        is_staged,
                        size_bytes,
                    },
                );
                if matches!(self.visibility, Visibility::Visible { .. }) {
                    self.visibility = Visibility::Visible {
                        trigger: Trigger::Manual,
                        pinned: self.is_pinned(),
                    };
                }
                effects.push(Effect::CancelAutoHide);
                effects.push(Effect::NotifyItemCount(self.items.len()));
                effects.push(Effect::Render);
            }
            Event::DroppedOnQuickFolder {
                folder_label,
                count,
            } => {
                self.dropped_on_folder_during_current_drag = true;
                if self.internal_drag_active {
                    self.internal_drag_dropped_on_folder = true;
                }
                let msg = if count <= 1 {
                    format!("Saved to {}", folder_label)
                } else {
                    format!("Saved {} items to {}", count, folder_label)
                };
                effects.push(Effect::ShowToast(msg));
                effects.push(Effect::RefreshRecent);
                if let Visibility::Visible {
                    trigger: Trigger::DragAuto | Trigger::HoverAuto,
                    pinned: false,
                } = self.visibility
                {
                    effects.push(Effect::ScheduleAutoHide {
                        delay_ms: FOLDER_DROP_HIDE_MS,
                    });
                }
            }
            Event::ItemRemoved(id) => {
                let removed: Vec<ShelfItem> =
                    self.items.iter().filter(|i| i.id == id).cloned().collect();
                if !removed.is_empty() {
                    self.items.retain(|i| i.id != id);
                    let evicted = self.push_undo_batch(removed);
                    if !evicted.is_empty() {
                        effects.push(Effect::CleanupStagedFiles(evicted));
                    }
                    effects.push(Effect::NotifyItemCount(self.items.len()));
                    effects.push(Effect::Render);
                }
            }
            Event::ShelfCleared => {
                if !self.items.is_empty() {
                    let removed = std::mem::take(&mut self.items);
                    let evicted = self.push_undo_batch(removed);
                    if !evicted.is_empty() {
                        effects.push(Effect::CleanupStagedFiles(evicted));
                    }
                    effects.push(Effect::NotifyItemCount(0));
                    effects.push(Effect::Render);
                }
            }
            Event::UndoRequested => {
                if let Some(batch) = self.undo_stack.pop() {
                    let count = batch.len();
                    let single_name = if count == 1 {
                        Some(batch[0].display_name.clone())
                    } else {
                        None
                    };
                    // Restore items in their original order at the top of the shelf without duplicating paths.
                    for item in batch.into_iter().rev() {
                        self.items.retain(|existing| existing.path != item.path);
                        let id = self.next_id;
                        self.next_id += 1;
                        self.items.insert(0, ShelfItem { id, ..item });
                    }
                    if matches!(self.visibility, Visibility::Visible { .. }) {
                        self.visibility = Visibility::Visible {
                            trigger: Trigger::Manual,
                            pinned: self.is_pinned(),
                        };
                    }
                    effects.push(Effect::CancelAutoHide);
                    effects.push(Effect::NotifyItemCount(self.items.len()));
                    effects.push(Effect::Render);
                    let msg = match single_name {
                        Some(name) => format!("Restored {}", name),
                        None => format!("Restored {} items", count),
                    };
                    effects.push(Effect::ShowToast(msg));
                }
            }
            Event::FilterSelected(filter) => {
                if self.filter != filter {
                    self.filter = filter;
                    effects.push(Effect::Render);
                }
            }
        }
        effects
    }
}

fn build_subtitle(
    path: &Path,
    kind: ItemKind,
    size_bytes: Option<u64>,
    is_staged: bool,
) -> String {
    let size_part = size_bytes.map(format_size);
    let loc_part = if is_staged {
        Some("Held copy".to_string())
    } else if kind == ItemKind::Folder {
        Some("Folder".to_string())
    } else {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    };

    match (size_part, loc_part) {
        (Some(sz), Some(loc)) => format!("{} · {}", sz, loc),
        (Some(sz), None) => sz,
        (None, Some(loc)) => loc,
        (None, None) => String::new(),
    }
}

pub fn classify_path(path: &Path, is_dir: bool) -> ItemKind {
    if is_dir {
        return ItemKind::Folder;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "avif" | "heic" | "ico") => {
            ItemKind::Image
        }
        Some("pdf" | "doc" | "docx" | "odt" | "rtf" | "ppt" | "pptx" | "xls" | "xlsx" | "csv") => {
            ItemKind::Document
        }
        Some("zip" | "tar" | "gz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "rpm" | "deb") => {
            ItemKind::Archive
        }
        Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v") => ItemKind::Video,
        Some("mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus") => ItemKind::Audio,
        Some("txt" | "md" | "rs" | "js" | "ts" | "py" | "json" | "toml" | "yaml" | "yml" | "sh" | "html" | "css") => {
            ItemKind::Text
        }
        Some("url" | "webloc" | "desktop") => ItemKind::Url,
        _ => ItemKind::Other,
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

pub fn sort_notifications(mut items: Vec<NotificationItem>) -> Vec<NotificationItem> {
    items.sort_by(|a, b| {
        b.timestamp_secs
            .cmp(&a.timestamp_secs)
            .then_with(|| a.id.cmp(&b.id))
    });
    items
}

pub fn format_relative_age(age_secs: u64) -> String {
    if age_secs < 45 {
        "just now".to_string()
    } else if age_secs < 3600 {
        format!("{}m ago", age_secs / 60)
    } else if age_secs < 86_400 {
        format!("{}h ago", age_secs / 3600)
    } else if age_secs < 86_400 * 14 {
        format!("{}d ago", age_secs / 86_400)
    } else {
        format!("{}w ago", age_secs / (86_400 * 7))
    }
}

pub fn fit_drag_icon_size(src_w: i32, src_h: i32, max_px: i32) -> (i32, i32) {
    let max_px = max_px.max(1);
    if src_w <= 0 || src_h <= 0 {
        return (max_px, max_px);
    }
    let min_px = 18.min(max_px);
    if src_w >= src_h {
        let h = ((src_h as f64 / src_w as f64) * max_px as f64).round() as i32;
        (max_px, h.clamp(min_px, max_px))
    } else {
        let w = ((src_w as f64 / src_h as f64) * max_px as f64).round() as i32;
        (w.clamp(min_px, max_px), max_px)
    }
}

pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' | '\n' | '\r' | '\t' => '-',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ' || c == '-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

pub fn unique_dest_path<F>(dir: &Path, filename: &str, exists: F) -> PathBuf
where
    F: Fn(&Path) -> bool,
{
    let candidate = dir.join(filename);
    if !exists(&candidate) {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|s| s.to_str());

    for n in 2..10_000 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{} ({}).{}", stem, n, e),
            _ => format!("{} ({})", stem, n),
        };
        let next = dir.join(name);
        if !exists(&next) {
            return next;
        }
    }
    dir.join(format!("{}-copy", filename))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn toggle_shows_and_hides_with_focus() {
        let mut s = ShelfState::new();
        let fx = s.handle(Event::ToggleRequested);
        assert!(s.is_visible());
        assert!(fx.contains(&Effect::ShowWindow { focus: true }));
        assert!(fx.contains(&Effect::RefreshRecent));

        let fx2 = s.handle(Event::ToggleRequested);
        assert!(!s.is_visible());
        assert!(fx2.contains(&Effect::HideWindow));
    }

    #[test]
    fn external_drag_shows_without_stealing_focus_and_hides_if_unused() {
        let mut s = ShelfState::new();
        let fx = s.handle(Event::ExternalDragStarted);
        assert!(s.is_visible());
        assert!(fx.contains(&Effect::ShowWindow { focus: false }));

        let fx_end = s.handle(Event::ExternalDragEnded);
        assert!(fx_end.contains(&Effect::ScheduleAutoHide {
            delay_ms: UNUSED_DRAG_HIDE_MS
        }));

        let fx_timer = s.handle(Event::AutoHideTimerFired);
        assert!(!s.is_visible());
        assert!(fx_timer.contains(&Effect::HideWindow));
    }

    #[test]
    fn internal_drag_does_not_trigger_external_drag_auto_show() {
        let mut s = ShelfState::new();
        s.handle(Event::InternalDragStarted(InternalDragSource::Recent));
        let fx = s.handle(Event::ExternalDragStarted);
        assert!(fx.is_empty());
        assert!(!s.is_visible());
    }

    #[test]
    fn dropping_on_shelf_keeps_window_open_after_drag_ends() {
        let mut s = ShelfState::new();
        s.handle(Event::ExternalDragStarted);
        let fx_drop = s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/slide.png"),
            display_name: "slide.png".into(),
            kind: ItemKind::Image,
            is_staged: false,
            size_bytes: Some(2048),
        });
        assert_eq!(s.items.len(), 1);
        assert!(fx_drop.contains(&Effect::NotifyItemCount(1)));

        let fx_end = s.handle(Event::ExternalDragEnded);
        assert!(s.is_visible());
        assert!(!fx_end.iter().any(|e| matches!(e, Effect::ScheduleAutoHide { .. })));

        // Auto-hide timer should do nothing now because shelf holds an item.
        let fx_timer = s.handle(Event::AutoHideTimerFired);
        assert!(fx_timer.is_empty());
        assert!(s.is_visible());
    }

    #[test]
    fn dropping_duplicate_path_moves_it_to_top_without_duplicating() {
        let mut s = ShelfState::new();
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/a.pdf"),
            display_name: "a.pdf".into(),
            kind: ItemKind::Document,
            is_staged: false,
            size_bytes: Some(100),
        });
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/b.pdf"),
            display_name: "b.pdf".into(),
            kind: ItemKind::Document,
            is_staged: false,
            size_bytes: Some(200),
        });
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/a.pdf"),
            display_name: "a.pdf".into(),
            kind: ItemKind::Document,
            is_staged: false,
            size_bytes: Some(100),
        });
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].display_name, "a.pdf");
        assert_eq!(s.items[1].display_name, "b.pdf");
    }

    #[test]
    fn dropping_on_quick_folder_shows_toast_and_schedules_hide_when_drag_auto() {
        let mut s = ShelfState::new();
        s.handle(Event::ExternalDragStarted);
        let fx = s.handle(Event::DroppedOnQuickFolder {
            folder_label: "Downloads".into(),
            count: 2,
        });
        assert!(fx.contains(&Effect::ShowToast("Saved 2 items to Downloads".into())));
        assert!(fx.contains(&Effect::ScheduleAutoHide {
            delay_ms: FOLDER_DROP_HIDE_MS
        }));
    }

    #[test]
    fn hover_clock_shows_and_auto_hides_after_drag_out_or_leave() {
        let mut s = ShelfState::new();
        let fx = s.handle(Event::HoverEntered);
        assert!(s.is_visible());
        assert!(fx.contains(&Effect::ShowWindow { focus: false }));

        // Pointer leaves clock bar to glide down into Ledge: grace timer starts.
        let fx_leave_bar = s.handle(Event::HoverLeft);
        assert!(fx_leave_bar.contains(&Effect::ScheduleAutoHide {
            delay_ms: HOVER_GRACE_HIDE_MS
        }));

        // Pointer enters Ledge window: grace timer cancelled.
        let fx_enter_win = s.handle(Event::PointerEntered);
        assert!(fx_enter_win.contains(&Effect::CancelAutoHide));

        // User drags a recent file out into another app and drops it: closes immediately.
        s.handle(Event::InternalDragStarted(InternalDragSource::Recent));
        let fx_tuck = s.handle(Event::InternalDragLeftWindow);
        assert!(fx_tuck.contains(&Effect::TuckWindowForDrag));
        s.handle(Event::PointerLeft);
        let fx_done = s.handle(Event::InternalDragEnded { succeeded: true });
        assert!(!s.is_visible());
        assert!(fx_done.contains(&Effect::HideWindow));
    }

    #[test]
    fn dragging_from_shelf_empties_shelf_closes_and_supports_undo() {
        let mut s = ShelfState::new();
        s.handle(Event::ExternalDragStarted);
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/deck.pdf"),
            display_name: "deck.pdf".into(),
            kind: ItemKind::Document,
            is_staged: true,
            size_bytes: Some(4096),
        });
        s.handle(Event::ExternalDragEnded);
        assert!(s.is_visible());
        assert_eq!(s.items.len(), 1);
        let item_id = s.items[0].id;

        // Drag out of shelf into another app: tucks when leaving, then empties & closes on drop.
        s.handle(Event::InternalDragStarted(InternalDragSource::Shelf(vec![
            item_id,
        ])));
        let fx_tuck = s.handle(Event::InternalDragLeftWindow);
        assert!(fx_tuck.contains(&Effect::TuckWindowForDrag));
        let fx_end = s.handle(Event::InternalDragEnded { succeeded: true });
        assert!(!s.is_visible());
        assert!(s.items.is_empty());
        assert!(s.can_undo());
        assert!(fx_end.contains(&Effect::NotifyItemCount(0)));
        assert!(fx_end.contains(&Effect::HideWindow));
        // Staged file must NOT be cleaned up while still in undo history.
        assert!(!fx_end
            .iter()
            .any(|e| matches!(e, Effect::CleanupStagedFiles(_))));

        // Re-open and Undo restores the shelf item.
        s.handle(Event::HoverEntered);
        let fx_undo = s.handle(Event::UndoRequested);
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.items[0].display_name, "deck.pdf");
        assert!(!s.can_undo());
        assert!(fx_undo.contains(&Effect::NotifyItemCount(1)));
        assert!(fx_undo.contains(&Effect::ShowToast("Restored deck.pdf".into())));
    }

    #[test]
    fn cancelled_shelf_drag_keeps_item_but_closes_if_dragged_out() {
        let mut s = ShelfState::new();
        s.handle(Event::ShowRequested);
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/photo.png"),
            display_name: "photo.png".into(),
            kind: ItemKind::Image,
            is_staged: false,
            size_bytes: Some(500),
        });
        let id = s.items[0].id;

        // Cancel while still inside Ledge: stays open, keeps item.
        s.handle(Event::InternalDragStarted(InternalDragSource::Shelf(vec![
            id,
        ])));
        let fx_inside = s.handle(Event::InternalDragEnded { succeeded: false });
        assert!(s.is_visible());
        assert_eq!(s.items.len(), 1);
        assert!(!fx_inside.contains(&Effect::HideWindow));

        // Drag outside Ledge then cancel (Esc / NoTarget): keeps item, closes cleanly.
        s.handle(Event::InternalDragStarted(InternalDragSource::Shelf(vec![
            id,
        ])));
        s.handle(Event::InternalDragLeftWindow);
        let fx_outside = s.handle(Event::InternalDragEnded { succeeded: false });
        assert!(!s.is_visible());
        assert_eq!(s.items.len(), 1);
        assert!(fx_outside.contains(&Effect::HideWindow));
    }

    #[test]
    fn dragging_all_from_shelf_and_undo_restores_order() {
        let mut s = ShelfState::new();
        s.handle(Event::ShowRequested);
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/one.txt"),
            display_name: "one.txt".into(),
            kind: ItemKind::Text,
            is_staged: false,
            size_bytes: Some(10),
        });
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/two.txt"),
            display_name: "two.txt".into(),
            kind: ItemKind::Text,
            is_staged: false,
            size_bytes: Some(20),
        });
        let ids: Vec<u64> = s.items.iter().map(|i| i.id).collect();
        s.handle(Event::InternalDragStarted(InternalDragSource::Shelf(ids)));
        s.handle(Event::InternalDragEnded { succeeded: true });
        assert!(s.items.is_empty());
        assert!(!s.is_visible());

        s.handle(Event::ShowRequested);
        s.handle(Event::UndoRequested);
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].display_name, "two.txt");
        assert_eq!(s.items[1].display_name, "one.txt");
    }

    #[test]
    fn external_drag_away_closes_even_when_shelf_already_holds_previous_item() {
        let mut s = ShelfState::new();
        s.handle(Event::ShowRequested);
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/old.txt"),
            display_name: "old.txt".into(),
            kind: ItemKind::Text,
            is_staged: false,
            size_bytes: Some(10),
        });
        s.handle(Event::HideRequested);
        assert!(!s.is_visible());

        // Later external drag opens Ledge, then user drags away without dropping.
        s.handle(Event::ExternalDragStarted);
        assert!(s.is_visible());
        let fx_leave = s.handle(Event::ExternalDragEnded);
        assert!(fx_leave.contains(&Effect::ScheduleAutoHide {
            delay_ms: UNUSED_DRAG_HIDE_MS
        }));
        let fx_hide = s.handle(Event::AutoHideTimerFired);
        assert!(!s.is_visible());
        assert!(fx_hide.contains(&Effect::HideWindow));
        assert_eq!(s.items.len(), 1);
    }

    #[test]
    fn dragging_recent_onto_shelf_keeps_window_open() {
        let mut s = ShelfState::new();
        s.handle(Event::HoverEntered);
        s.handle(Event::InternalDragStarted(InternalDragSource::Recent));
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/recent.png"),
            display_name: "recent.png".into(),
            kind: ItemKind::Image,
            is_staged: false,
            size_bytes: Some(100),
        });
        let fx = s.handle(Event::InternalDragEnded { succeeded: true });
        assert!(s.is_visible());
        assert_eq!(s.items.len(), 1);
        assert!(!fx.contains(&Effect::HideWindow));
    }

    #[test]
    fn shelf_item_dropped_onto_own_shelf_is_ignored() {
        let mut s = ShelfState::new();
        s.handle(Event::ShowRequested);
        s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/keep.pdf"),
            display_name: "keep.pdf".into(),
            kind: ItemKind::Document,
            is_staged: false,
            size_bytes: Some(100),
        });
        let id = s.items[0].id;
        s.handle(Event::InternalDragStarted(InternalDragSource::Shelf(vec![
            id,
        ])));
        let fx_self = s.handle(Event::ItemDroppedOnShelf {
            path: PathBuf::from("/tmp/keep.pdf"),
            display_name: "keep.pdf".into(),
            kind: ItemKind::Document,
            is_staged: false,
            size_bytes: Some(100),
        });
        assert!(fx_self.is_empty());
        s.handle(Event::InternalDragEnded { succeeded: false });
        assert_eq!(s.items.len(), 1);
        assert!(s.is_visible());
    }

    #[test]
    fn pin_prevents_auto_hide() {
        let mut s = ShelfState::new();
        s.handle(Event::ExternalDragStarted);
        s.handle(Event::PinToggled);
        assert!(s.is_pinned());
        let fx = s.handle(Event::ExternalDragEnded);
        assert!(!fx.iter().any(|e| matches!(e, Effect::ScheduleAutoHide { .. })));
    }

    #[test]
    fn hiding_resets_pointer_inside_for_subsequent_drag_auto_hide() {
        let mut s = ShelfState::new();
        s.handle(Event::HoverEntered);
        s.handle(Event::PointerEntered);
        s.handle(Event::HideRequested);
        assert!(!s.is_visible());
        assert!(!s.pointer_inside);

        // Next drag-auto open/leave should still schedule auto-hide cleanly.
        s.handle(Event::ExternalDragStarted);
        let fx = s.handle(Event::ExternalDragEnded);
        assert!(fx.contains(&Effect::ScheduleAutoHide {
            delay_ms: UNUSED_DRAG_HIDE_MS
        }));
    }

    #[test]
    fn hover_auto_then_external_drag_without_drop_auto_hides() {
        let mut s = ShelfState::new();
        s.handle(Event::HoverEntered);
        s.handle(Event::HoverLeft);
        s.handle(Event::ExternalDragStarted);
        let fx = s.handle(Event::ExternalDragEnded);
        assert!(fx.contains(&Effect::ScheduleAutoHide {
            delay_ms: UNUSED_DRAG_HIDE_MS
        }));
        let fx_hide = s.handle(Event::AutoHideTimerFired);
        assert!(!s.is_visible());
        assert!(fx_hide.contains(&Effect::HideWindow));
    }

    #[test]
    fn reentering_drag_before_auto_hide_cancels_hide() {
        let mut s = ShelfState::new();
        s.handle(Event::ExternalDragStarted);
        let fx_leave = s.handle(Event::ExternalDragEnded);
        assert!(fx_leave.contains(&Effect::ScheduleAutoHide {
            delay_ms: UNUSED_DRAG_HIDE_MS
        }));

        let fx_reenter = s.handle(Event::ExternalDragStarted);
        assert!(fx_reenter.contains(&Effect::CancelAutoHide));
        assert!(s.is_visible());

        // Stale timer firing while re-engaged must not hide Ledge.
        let fx_timer = s.handle(Event::AutoHideTimerFired);
        assert!(fx_timer.is_empty());
        assert!(s.is_visible());
    }

    #[test]
    fn sort_notifications_newest_first() {
        let sorted = sort_notifications(vec![
            NotificationItem {
                id: "1".into(),
                app_name: "Slack".into(),
                icon_name: "mail-unread-symbolic".into(),
                title: "Older".into(),
                body: "hi".into(),
                timestamp_secs: 100,
            },
            NotificationItem {
                id: "2".into(),
                app_name: "Telegram".into(),
                icon_name: "mail-unread-symbolic".into(),
                title: "Newer".into(),
                body: "yo".into(),
                timestamp_secs: 200,
            },
        ]);
        assert_eq!(sorted[0].id, "2");
        assert_eq!(sorted[1].id, "1");
    }

    #[test]
    fn classify_paths_correctly() {
        assert_eq!(classify_path(Path::new("/a/photo.WEBP"), false), ItemKind::Image);
        assert_eq!(classify_path(Path::new("/a/deck.pdf"), false), ItemKind::Document);
        assert_eq!(classify_path(Path::new("/a/pkg.tar.zst"), false), ItemKind::Archive);
        assert_eq!(classify_path(Path::new("/a/dir"), true), ItemKind::Folder);
        assert_eq!(classify_path(Path::new("/a/clip.mp4"), false), ItemKind::Video);
        assert_eq!(classify_path(Path::new("/a/notes.md"), false), ItemKind::Text);
    }

    #[test]
    fn format_size_and_age() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(format_relative_age(10), "just now");
        assert_eq!(format_relative_age(180), "3m ago");
        assert_eq!(format_relative_age(7200), "2h ago");
        assert_eq!(format_relative_age(172_800), "2d ago");
    }

    #[test]
    fn unique_dest_path_avoids_collisions() {
        let existing: HashSet<PathBuf> = [
            PathBuf::from("/dl/photo.png"),
            PathBuf::from("/dl/photo (2).png"),
        ]
        .into_iter()
        .collect();
        let out = unique_dest_path(Path::new("/dl"), "photo.png", |p| existing.contains(p));
        assert_eq!(out, PathBuf::from("/dl/photo (3).png"));
    }

    #[test]
    fn sanitize_filename_strips_bad_chars() {
        assert_eq!(sanitize_filename("  foo/bar\\baz.png ", "clip.txt"), "foo-bar-baz.png");
        assert_eq!(sanitize_filename("...///...", "clip.txt"), "clip.txt");
    }

    #[test]
    fn fit_drag_icon_size_preserves_aspect_and_clamps() {
        // Wide screenshot (e.g. 2622x1206 -> 72x33)
        assert_eq!(fit_drag_icon_size(2622, 1206, 72), (72, 33));
        // Square image
        assert_eq!(fit_drag_icon_size(144, 144, 72), (72, 72));
        // Tall portrait image (9:16 -> 41x72)
        assert_eq!(fit_drag_icon_size(1080, 1920, 72), (41, 72));
        // Extreme panorama clamps minor axis so icon stays visible
        assert_eq!(fit_drag_icon_size(4000, 100, 72), (72, 18));
        // Invalid dimensions fall back safely
        assert_eq!(fit_drag_icon_size(0, 0, 72), (72, 72));
    }
}
