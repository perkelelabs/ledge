use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gtk4::cairo;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::glib::translate::ToGlibPtr;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, ContentFit, CssProvider,
    DropTarget, EventControllerKey, EventControllerMotion, Image, Label, Orientation, Overflow,
    Picture, ScrolledWindow, Separator, Widget,
};

use crate::core::{
    classify_path, fit_drag_icon_size, format_relative_age, format_size, Effect, Event,
    InternalDragSource, ItemKind, NotificationItem, RecentFilter, ShelfItem, ShelfState,
};
use crate::notifications::{
    activate_notification, clear_notifications, dismiss_notification, fetch_notifications,
    open_calendar, subscribe_notifications_changed,
};
use crate::recent::{
    default_quick_folders, default_recent_roots, filter_recent, home_dir, now_unix_secs,
    scan_recent_entries, QuickFolder, RecentEntry, RecentSource,
};
use crate::staging::{
    cleanup_staged_file, copy_into_folder, save_staged_png_bytes, save_staged_text,
};

const MAX_RECENT_SCAN: usize = 40;
const MAX_RECENT_VISIBLE: usize = 10;
const MAX_THUMB_BYTES: u64 = 32 * 1024 * 1024;
const THUMB_DECODE_MAX_PX: i32 = 144;
const DRAG_ICON_MAX_PX: i32 = 72;

const CSS: &str = r#"
window.ledge-window {
    background-color: transparent;
}

.ledge-shell {
    background-color: rgba(20, 20, 24, 0.97);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-top: none;
    border-radius: 0 0 18px 18px;
    padding: 10px 14px 12px 14px;
    color: #f2f2f5;
}

.ledge-header {
    margin-bottom: 6px;
}

.ledge-title {
    font-weight: 700;
    font-size: 13.5px;
    letter-spacing: 0.2px;
    color: #ffffff;
}

.ledge-badge {
    background-color: rgba(98, 160, 234, 0.22);
    color: #99c1f1;
    border-radius: 999px;
    padding: 1px 8px;
    font-size: 11px;
    font-weight: 600;
}

.ledge-notif-badge {
    background-color: rgba(246, 211, 45, 0.18);
    color: #f9f06b;
    border-radius: 999px;
    padding: 1px 8px;
    font-size: 11px;
    font-weight: 600;
}

.ledge-notif-card {
    background-color: rgba(255, 255, 255, 0.055);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 10px;
    padding: 6px 8px;
    margin-bottom: 4px;
}

.ledge-notif-card:hover {
    background-color: rgba(255, 255, 255, 0.10);
    border-color: rgba(255, 255, 255, 0.15);
}

button.ledge-notif-main {
    background: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    padding: 0;
    min-height: 0;
    min-width: 0;
}

.ledge-notif-icon-box {
    min-width: 28px;
    min-height: 28px;
    border-radius: 7px;
    background-color: rgba(255, 255, 255, 0.08);
}

.ledge-notif-meta {
    font-size: 11px;
    color: rgba(242, 242, 245, 0.48);
}

.ledge-notif-body {
    font-size: 11.5px;
    color: rgba(242, 242, 245, 0.72);
}

button.ledge-clear-link {
    background: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    padding: 1px 6px;
    min-height: 20px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    color: rgba(242, 242, 245, 0.56);
}

button.ledge-clear-link:hover {
    background-color: rgba(255, 255, 255, 0.09);
    color: #ffffff;
}

button.ledge-undo-btn {
    background: none;
    background-color: rgba(98, 160, 234, 0.16);
    border: 1px solid rgba(98, 160, 234, 0.34);
    box-shadow: none;
    padding: 1px 7px;
    min-height: 20px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    color: #b7d5ff;
}

button.ledge-undo-btn:hover {
    background-color: rgba(98, 160, 234, 0.28);
    border-color: rgba(98, 160, 234, 0.55);
    color: #ffffff;
}

button.ledge-icon-btn {
    min-width: 24px;
    min-height: 24px;
    padding: 3px 5px;
    border-radius: 7px;
    background: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: rgba(242, 242, 245, 0.72);
}

button.ledge-icon-btn:hover {
    background-color: rgba(255, 255, 255, 0.11);
    color: #ffffff;
}

button.ledge-icon-btn.pinned {
    background-color: rgba(98, 160, 234, 0.28);
    color: #99c1f1;
}

.ledge-section-label {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.5px;
    color: rgba(242, 242, 245, 0.52);
    margin-top: 2px;
    margin-bottom: 4px;
}

.ledge-dropzone {
    border: 1.5px dashed rgba(255, 255, 255, 0.18);
    border-radius: 12px;
    background-color: rgba(255, 255, 255, 0.03);
    padding: 14px 10px;
    transition: background-color 120ms ease, border-color 120ms ease;
}

.ledge-dropzone.drop-hover,
.ledge-shelf-container.drop-hover {
    border-color: #62a0ea;
    background-color: rgba(98, 160, 234, 0.14);
}

.ledge-shelf-container {
    border: 1.5px solid transparent;
    border-radius: 12px;
    padding: 2px;
    transition: background-color 120ms ease, border-color 120ms ease;
}

.ledge-drop-title {
    font-size: 12.5px;
    font-weight: 600;
    color: rgba(242, 242, 245, 0.86);
}

.ledge-drop-hint {
    font-size: 11px;
    color: rgba(242, 242, 245, 0.50);
}

.ledge-drag-all {
    background-color: rgba(98, 160, 234, 0.20);
    border: 1px solid rgba(98, 160, 234, 0.38);
    border-radius: 10px;
    padding: 6px 10px;
    margin-bottom: 6px;
}

.ledge-drag-all:hover {
    background-color: rgba(98, 160, 234, 0.30);
}

.ledge-drag-all-label {
    font-size: 12px;
    font-weight: 600;
    color: #cfe4ff;
}

.ledge-card {
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 10px;
    padding: 6px 8px;
    margin-bottom: 5px;
}

.ledge-card:hover {
    background-color: rgba(255, 255, 255, 0.11);
    border-color: rgba(255, 255, 255, 0.16);
}

.ledge-recent-row {
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 9px;
    padding: 5px 7px;
    margin-bottom: 2px;
}

.ledge-recent-row:hover {
    background-color: rgba(255, 255, 255, 0.08);
    border-color: rgba(255, 255, 255, 0.08);
}

.ledge-thumb-box {
    min-width: 34px;
    min-height: 34px;
    border-radius: 7px;
    background-color: rgba(255, 255, 255, 0.07);
}

.ledge-item-name {
    font-size: 12.5px;
    font-weight: 600;
    color: #f4f4f7;
}

.ledge-item-sub {
    font-size: 11px;
    color: rgba(242, 242, 245, 0.54);
}

button.ledge-folder-chip {
    background: none;
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 10px;
    padding: 6px 8px;
    box-shadow: none;
    color: #ececf0;
    font-size: 11.5px;
    font-weight: 600;
    transition: background-color 120ms ease, border-color 120ms ease;
}

button.ledge-folder-chip:hover {
    background-color: rgba(255, 255, 255, 0.12);
}

button.ledge-folder-chip.drop-hover {
    background-color: rgba(87, 227, 137, 0.20);
    border-color: #57e389;
    color: #ffffff;
}

button.ledge-filter-btn {
    padding: 2px 7px;
    min-height: 22px;
    min-width: 0;
    border-radius: 7px;
    border: none;
    background: none;
    background-color: transparent;
    box-shadow: none;
    color: rgba(242, 242, 245, 0.56);
    font-size: 11px;
    font-weight: 600;
}

button.ledge-filter-btn:hover {
    background-color: rgba(255, 255, 255, 0.08);
    color: #ffffff;
}

button.ledge-filter-btn.active {
    background-color: rgba(255, 255, 255, 0.15);
    color: #ffffff;
}

.ledge-vsep {
    background-color: rgba(255, 255, 255, 0.08);
    margin-left: 4px;
    margin-right: 4px;
}

.ledge-sep {
    background-color: rgba(255, 255, 255, 0.08);
    margin-top: 6px;
    margin-bottom: 6px;
}

.ledge-toast {
    background-color: rgba(46, 194, 126, 0.22);
    border: 1px solid rgba(87, 227, 137, 0.42);
    color: #b7f5cf;
    border-radius: 9px;
    padding: 5px 10px;
    font-size: 11.5px;
    font-weight: 600;
    margin-top: 4px;
}

.ledge-empty-recent {
    font-size: 11.5px;
    color: rgba(242, 242, 245, 0.45);
    padding: 8px 4px;
}

.ledge-drag-preview {
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.28);
    background-color: rgba(20, 20, 24, 0.90);
}
"#;

pub struct LedgeController {
    app: Application,
    window: ApplicationWindow,
    state: RefCell<ShelfState>,
    recent_roots: Vec<(RecentSource, PathBuf)>,
    quick_folders: Vec<QuickFolder>,
    recent_entries: RefCell<Vec<RecentEntry>>,
    notifications: RefCell<Vec<NotificationItem>>,
    thumb_cache: RefCell<HashMap<(PathBuf, u64), gdk::Texture>>,
    auto_hide_source: RefCell<Option<glib::SourceId>>,
    toast_source: RefCell<Option<glib::SourceId>>,
    _notif_sub: RefCell<Option<gio::SignalSubscriptionId>>,

    badge_label: Label,
    notif_badge_label: Label,
    pin_button: Button,
    clear_button: Button,
    undo_button: Button,
    notif_section: GtkBox,
    notif_list_box: GtkBox,
    notif_sep: Separator,
    shelf_box: GtkBox,
    recent_box: GtkBox,
    filter_buttons: Vec<(RecentFilter, Button)>,
    toast_label: Label,
}

impl LedgeController {
    pub fn new(app: &Application) -> Rc<Self> {
        load_css();

        let home = home_dir();
        let quick_folders = default_quick_folders(&home);
        let recent_roots = default_recent_roots(&home);
        let initial_recent = scan_recent_entries(&recent_roots, MAX_RECENT_SCAN);
        let initial_notifs = fetch_notifications();

        let window = ApplicationWindow::builder()
            .application(app)
            .title("Ledge")
            .decorated(false)
            .resizable(false)
            .default_width(672)
            .hide_on_close(true)
            .build();
        window.add_css_class("ledge-window");

        let shell = GtkBox::new(Orientation::Vertical, 4);
        shell.add_css_class("ledge-shell");

        // Header bar
        let header = GtkBox::new(Orientation::Horizontal, 6);
        header.add_css_class("ledge-header");

        let title_icon = Image::from_icon_name("folder-drag-accept-symbolic");
        title_icon.set_pixel_size(15);
        let title_label = Label::new(Some("Ledge"));
        title_label.add_css_class("ledge-title");

        let badge_label = Label::new(None);
        badge_label.add_css_class("ledge-badge");
        badge_label.set_visible(false);

        let notif_badge_label = Label::new(None);
        notif_badge_label.add_css_class("ledge-notif-badge");
        notif_badge_label.set_visible(false);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);

        let calendar_button = Button::from_icon_name("x-office-calendar-symbolic");
        calendar_button.add_css_class("ledge-icon-btn");
        calendar_button.set_tooltip_text(Some("Open Calendar"));

        let files_button = Button::from_icon_name("system-file-manager-symbolic");
        files_button.add_css_class("ledge-icon-btn");
        files_button.set_tooltip_text(Some("Open Files"));

        let clear_button = Button::from_icon_name("edit-clear-all-symbolic");
        clear_button.add_css_class("ledge-icon-btn");
        clear_button.set_tooltip_text(Some("Clear shelf"));
        clear_button.set_visible(false);

        let pin_button = Button::from_icon_name("view-pin-symbolic");
        pin_button.add_css_class("ledge-icon-btn");
        pin_button.set_tooltip_text(Some("Pin shelf on screen"));

        let close_button = Button::from_icon_name("window-close-symbolic");
        close_button.add_css_class("ledge-icon-btn");
        close_button.set_tooltip_text(Some("Hide (Esc)"));

        header.append(&title_icon);
        header.append(&title_label);
        header.append(&badge_label);
        header.append(&notif_badge_label);
        header.append(&spacer);
        header.append(&calendar_button);
        header.append(&files_button);
        header.append(&clear_button);
        header.append(&pin_button);
        header.append(&close_button);
        shell.append(&header);

        // Live GNOME Notifications section (visible when notifications exist and not mid-drag)
        let notif_section = GtkBox::new(Orientation::Vertical, 4);
        notif_section.set_visible(false);

        let notif_header = GtkBox::new(Orientation::Horizontal, 6);
        let notif_heading = Label::new(Some("NOTIFICATIONS"));
        notif_heading.set_halign(Align::Start);
        notif_heading.set_hexpand(true);
        notif_heading.add_css_class("ledge-section-label");
        let clear_notifs_btn = Button::with_label("Clear all");
        clear_notifs_btn.add_css_class("ledge-clear-link");
        notif_header.append(&notif_heading);
        notif_header.append(&clear_notifs_btn);
        notif_section.append(&notif_header);

        let notif_list_box = GtkBox::new(Orientation::Vertical, 0);
        let notif_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(142)
            .child(&notif_list_box)
            .build();
        notif_section.append(&notif_scroll);
        shell.append(&notif_section);

        let notif_sep = Separator::new(Orientation::Horizontal);
        notif_sep.add_css_class("ledge-sep");
        notif_sep.set_visible(false);
        shell.append(&notif_sep);

        // Two-column horizontal body for top-center dropdown layout
        let body = GtkBox::new(Orientation::Horizontal, 10);

        // Left column: Drop shelf + Quick drop folders
        let left_col = GtkBox::new(Orientation::Vertical, 4);
        left_col.set_size_request(300, -1);

        let shelf_header = GtkBox::new(Orientation::Horizontal, 6);
        let shelf_heading = Label::new(Some("SHELF"));
        shelf_heading.set_halign(Align::Start);
        shelf_heading.set_hexpand(true);
        shelf_heading.add_css_class("ledge-section-label");

        let undo_button = Button::new();
        undo_button.add_css_class("ledge-undo-btn");
        let undo_inner = GtkBox::new(Orientation::Horizontal, 4);
        let undo_icon = Image::from_icon_name("edit-undo-symbolic");
        undo_icon.set_pixel_size(12);
        let undo_lbl = Label::new(Some("Undo"));
        undo_inner.append(&undo_icon);
        undo_inner.append(&undo_lbl);
        undo_button.set_child(Some(&undo_inner));
        undo_button.set_tooltip_text(Some("Restore removed shelf items (Ctrl+Z)"));
        undo_button.set_visible(false);

        shelf_header.append(&shelf_heading);
        shelf_header.append(&undo_button);
        left_col.append(&shelf_header);

        let shelf_box = GtkBox::new(Orientation::Vertical, 0);
        shelf_box.add_css_class("ledge-shelf-container");
        let shelf_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(152)
            .child(&shelf_box)
            .build();
        left_col.append(&shelf_scroll);

        let sep1 = Separator::new(Orientation::Horizontal);
        sep1.add_css_class("ledge-sep");
        left_col.append(&sep1);

        let folders_heading = Label::new(Some("DROP TO FOLDER"));
        folders_heading.set_halign(Align::Start);
        folders_heading.add_css_class("ledge-section-label");
        left_col.append(&folders_heading);

        let folders_grid = GtkBox::new(Orientation::Vertical, 5);
        left_col.append(&folders_grid);

        // Vertical divider
        let vsep = Separator::new(Orientation::Vertical);
        vsep.add_css_class("ledge-vsep");

        // Right column: Recent files
        let right_col = GtkBox::new(Orientation::Vertical, 4);
        right_col.set_hexpand(true);
        right_col.set_size_request(320, -1);

        let recent_header = GtkBox::new(Orientation::Horizontal, 3);
        let recent_heading = Label::new(Some("RECENT"));
        recent_heading.set_halign(Align::Start);
        recent_heading.set_hexpand(true);
        recent_heading.add_css_class("ledge-section-label");
        recent_header.append(&recent_heading);

        let mut filter_buttons = Vec::new();
        for f in [
            RecentFilter::All,
            RecentFilter::Downloads,
            RecentFilter::Desktop,
            RecentFilter::Screenshots,
        ] {
            let btn = Button::with_label(f.label());
            btn.add_css_class("ledge-filter-btn");
            if f == RecentFilter::All {
                btn.add_css_class("active");
            }
            recent_header.append(&btn);
            filter_buttons.push((f, btn));
        }
        right_col.append(&recent_header);

        let recent_box = GtkBox::new(Orientation::Vertical, 0);
        let recent_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(188)
            .vexpand(true)
            .child(&recent_box)
            .build();
        right_col.append(&recent_scroll);

        body.append(&left_col);
        body.append(&vsep);
        body.append(&right_col);
        shell.append(&body);

        // Toast confirmation bar
        let toast_label = Label::new(None);
        toast_label.add_css_class("ledge-toast");
        toast_label.set_visible(false);
        toast_label.set_halign(Align::Fill);
        shell.append(&toast_label);

        window.set_child(Some(&shell));

        let ctrl = Rc::new(Self {
            app: app.clone(),
            window: window.clone(),
            state: RefCell::new(ShelfState::new()),
            recent_roots,
            quick_folders,
            recent_entries: RefCell::new(initial_recent),
            notifications: RefCell::new(initial_notifs),
            thumb_cache: RefCell::new(HashMap::new()),
            auto_hide_source: RefCell::new(None),
            toast_source: RefCell::new(None),
            _notif_sub: RefCell::new(None),
            badge_label,
            notif_badge_label,
            pin_button: pin_button.clone(),
            clear_button: clear_button.clone(),
            undo_button: undo_button.clone(),
            notif_section,
            notif_list_box,
            notif_sep,
            shelf_box: shelf_box.clone(),
            recent_box,
            filter_buttons,
            toast_label,
        });

        // Build quick drop folder rows (2 per row)
        ctrl.populate_quick_folders(&folders_grid);

        // Wire DropTarget on the shelf box
        ctrl.attach_shelf_drop_target(&shelf_box);

        // Wire header buttons
        {
            let c = Rc::clone(&ctrl);
            calendar_button.connect_clicked(move |_| {
                c.dispatch(Event::HideRequested);
                open_calendar();
            });
        }
        {
            let c = Rc::clone(&ctrl);
            clear_notifs_btn.connect_clicked(move |_| {
                clear_notifications();
                c.notifications.borrow_mut().clear();
                c.render();
            });
        }
        files_button.connect_clicked(|_| {
            open_in_files(None);
        });
        {
            let c = Rc::clone(&ctrl);
            clear_button.connect_clicked(move |_| {
                c.dispatch(Event::ShelfCleared);
            });
        }
        {
            let c = Rc::clone(&ctrl);
            undo_button.connect_clicked(move |_| {
                c.dispatch(Event::UndoRequested);
            });
        }
        {
            let c = Rc::clone(&ctrl);
            pin_button.connect_clicked(move |_| {
                c.dispatch(Event::PinToggled);
            });
        }
        {
            let c = Rc::clone(&ctrl);
            close_button.connect_clicked(move |_| {
                c.dispatch(Event::HideRequested);
            });
        }

        // Filter buttons
        for (filter, btn) in &ctrl.filter_buttons {
            let c = Rc::clone(&ctrl);
            let f = *filter;
            btn.connect_clicked(move |_| {
                c.dispatch(Event::FilterSelected(f));
            });
        }

        // Escape hides window; Ctrl+Z (or Cmd+Z via lnxmac) undoes shelf removal
        let key_ctrl = EventControllerKey::new();
        {
            let c = Rc::clone(&ctrl);
            key_ctrl.connect_key_pressed(move |_, key, _, mods| {
                if key == gdk::Key::Escape {
                    c.dispatch(Event::HideRequested);
                    glib::Propagation::Stop
                } else if mods.contains(gdk::ModifierType::CONTROL_MASK)
                    && matches!(key, gdk::Key::z | gdk::Key::Z)
                {
                    c.dispatch(Event::UndoRequested);
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        window.add_controller(key_ctrl);

        // Track pointer enter/leave so auto-hide never fires while cursor is over shelf
        let motion_ctrl = EventControllerMotion::new();
        {
            let c = Rc::clone(&ctrl);
            motion_ctrl.connect_enter(move |_, _, _| {
                c.dispatch(Event::PointerEntered);
            });
        }
        {
            let c = Rc::clone(&ctrl);
            motion_ctrl.connect_leave(move |_| {
                c.dispatch(Event::PointerLeft);
            });
        }
        shell.add_controller(motion_ctrl);

        // Subscribe to live notification updates from GNOME Shell bridge
        {
            let c = Rc::clone(&ctrl);
            let sub = subscribe_notifications_changed(move || {
                let latest = fetch_notifications();
                *c.notifications.borrow_mut() = latest;
                c.render();
            });
            *ctrl._notif_sub.borrow_mut() = sub;
        }

        ctrl.render();
        ctrl
    }

    pub fn add_path_to_shelf(self: &Rc<Self>, path: PathBuf, is_staged: bool) {
        if !path.exists() {
            return;
        }
        let meta = std::fs::metadata(&path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = if is_dir {
            None
        } else {
            meta.as_ref().map(|m| m.len())
        };
        let display_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("File")
            .to_string();
        let kind = classify_path(&path, is_dir);
        self.dispatch(Event::ItemDroppedOnShelf {
            path,
            display_name,
            kind,
            is_staged,
            size_bytes,
        });
    }

    pub fn render_snapshot_to_png(
        self: &Rc<Self>,
        out_path: PathBuf,
        with_demo_notifs: bool,
        with_demo_undo: bool,
    ) {
        let saved_notifs = if with_demo_notifs {
            let prev = self.notifications.borrow().clone();
            let now = now_unix_secs();
            *self.notifications.borrow_mut() = vec![
                NotificationItem {
                    id: "demo-1".into(),
                    app_name: "Messages".into(),
                    icon_name: "mail-unread-symbolic".into(),
                    title: "Alex".into(),
                    body: "Uploaded the updated deck, ready for review?".into(),
                    timestamp_secs: now.saturating_sub(120),
                },
                NotificationItem {
                    id: "demo-2".into(),
                    app_name: "Firefox".into(),
                    icon_name: "web-browser-symbolic".into(),
                    title: "Download complete".into(),
                    body: "quarterly-roadmap.pdf (4.2 MB)".into(),
                    timestamp_secs: now.saturating_sub(540),
                },
            ];
            Some(prev)
        } else {
            None
        };
        let saved_undo = if with_demo_undo {
            let mut st = self.state.borrow_mut();
            let prev = st.undo_stack.clone();
            st.undo_stack.push(vec![ShelfItem {
                id: 999,
                path: PathBuf::from("/tmp/slides.pdf"),
                display_name: "slides.pdf".into(),
                subtitle: "2.1 MB".into(),
                kind: ItemKind::Document,
                is_staged: false,
                size_bytes: Some(2_100_000),
            }]);
            Some(prev)
        } else {
            None
        };
        self.dispatch(Event::ShowRequested);
        if with_demo_notifs || with_demo_undo {
            if with_demo_notifs {
                // Re-apply demo notifications after ShowRequested's RefreshRecent.
                let now = now_unix_secs();
                *self.notifications.borrow_mut() = vec![
                    NotificationItem {
                        id: "demo-1".into(),
                        app_name: "Messages".into(),
                        icon_name: "mail-unread-symbolic".into(),
                        title: "Alex".into(),
                        body: "Uploaded the updated deck, ready for review?".into(),
                        timestamp_secs: now.saturating_sub(120),
                    },
                    NotificationItem {
                        id: "demo-2".into(),
                        app_name: "Firefox".into(),
                        icon_name: "web-browser-symbolic".into(),
                        title: "Download complete".into(),
                        body: "quarterly-roadmap.pdf (4.2 MB)".into(),
                        timestamp_secs: now.saturating_sub(540),
                    },
                ];
            }
            self.render();
        }
        let win = self.window.clone();
        let ctrl = Rc::clone(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || {
            let width = win.width().max(314) as f64;
            let height = win.height().max(260) as f64;
            let paintable = gtk4::WidgetPaintable::new(Some(&win));
            let snapshot = gtk4::Snapshot::new();
            paintable.snapshot(&snapshot, width, height);
            if let Some(node) = snapshot.to_node() {
                if let Some(renderer) = win.renderer() {
                    let texture = renderer.render_texture(&node, None);
                    if let Err(err) = texture.save_to_png(&out_path) {
                        eprintln!("snapshot save failed: {}", err);
                    }
                }
            }
            if let Some(prev) = saved_notifs {
                *ctrl.notifications.borrow_mut() = prev;
            }
            if let Some(prev_undo) = saved_undo {
                ctrl.state.borrow_mut().undo_stack = prev_undo;
            }
            ctrl.render();
            ctrl.dispatch(Event::HideRequested);
        });
    }

    pub fn dispatch(self: &Rc<Self>, event: Event) {
        let effects = self.state.borrow_mut().handle(event);
        for effect in effects {
            self.apply_effect(effect);
        }
    }

    fn apply_effect(self: &Rc<Self>, effect: Effect) {
        match effect {
            Effect::ShowWindow { focus } => {
                self.restore_window_input_region();
                if focus {
                    self.window.present();
                } else {
                    // Show without requesting keyboard activation so active Wayland drag is undisturbed.
                    self.window.set_visible(true);
                }
            }
            Effect::HideWindow => {
                self.window.set_visible(false);
                self.restore_window_input_region();
            }
            Effect::TuckWindowForDrag => {
                // Keep Wayland surface mapped so the active drag stays alive, while making the
                // window drop-through so the user can drop anywhere underneath Ledge.
                if let Some(surface) = self.window.surface() {
                    let empty = cairo::Region::create();
                    surface.set_input_region(&empty);
                    self.window.queue_draw();
                }
            }
            Effect::RestoreWindowInput => {
                self.restore_window_input_region();
            }
            Effect::ScheduleAutoHide { delay_ms } => {
                self.cancel_auto_hide();
                let c = Rc::clone(self);
                let id = glib::timeout_add_local_once(
                    std::time::Duration::from_millis(delay_ms as u64),
                    move || {
                        c.auto_hide_source.borrow_mut().take();
                        c.dispatch(Event::AutoHideTimerFired);
                    },
                );
                *self.auto_hide_source.borrow_mut() = Some(id);
            }
            Effect::CancelAutoHide => {
                self.cancel_auto_hide();
            }
            Effect::RefreshRecent => {
                let entries = scan_recent_entries(&self.recent_roots, MAX_RECENT_SCAN);
                *self.recent_entries.borrow_mut() = entries;
                let latest_notifs = fetch_notifications();
                *self.notifications.borrow_mut() = latest_notifs;
            }
            Effect::Render => {
                self.render();
            }
            Effect::ShowToast(msg) => {
                self.show_toast(&msg);
            }
            Effect::NotifyItemCount(count) => {
                self.set_action_state("item-count", &(count as i32).to_variant());
            }
            Effect::NotifyInternalDrag(active) => {
                self.set_action_state("internal-drag", &active.to_variant());
            }
            Effect::NotifyPinned(pinned) => {
                self.set_action_state("pinned", &pinned.to_variant());
            }
            Effect::CleanupStagedFiles(paths) => {
                for p in paths {
                    cleanup_staged_file(&p);
                }
            }
        }
    }

    fn set_action_state(&self, name: &str, value: &glib::Variant) {
        if let Some(action) = self
            .app
            .lookup_action(name)
            .and_then(|a| a.downcast::<gio::SimpleAction>().ok())
        {
            action.set_state(value);
        }
    }

    fn restore_window_input_region(&self) {
        if let Some(surface) = self.window.surface() {
            // Reset GDK/Wayland input region to NULL so the entire surface stays reactive at any
            // size. Setting a fixed width x height rectangle while hidden/unmapped clamped to 1x1
            // because widget width/height are 0 while hidden, making the whole window click-through.
            // gdk4-rs 0.9 exposes set_input_region as non-nullable even though GTK4's Gdk-4.0.gir
            // annotates region as nullable="1" allow-none="1".
            unsafe {
                gdk::ffi::gdk_surface_set_input_region(
                    surface.to_glib_none().0,
                    std::ptr::null_mut(),
                );
            }
            if self.window.is_visible() {
                self.window.queue_draw();
            }
        }
    }

    fn cancel_auto_hide(&self) {
        if let Some(id) = self.auto_hide_source.borrow_mut().take() {
            id.remove();
        }
    }

    fn show_toast(self: &Rc<Self>, message: &str) {
        if let Some(id) = self.toast_source.borrow_mut().take() {
            id.remove();
        }
        self.toast_label.set_text(message);
        self.toast_label.set_visible(true);
        let c = Rc::clone(self);
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(2200), move || {
            c.toast_source.borrow_mut().take();
            c.toast_label.set_visible(false);
        });
        *self.toast_source.borrow_mut() = Some(id);
    }

    fn populate_quick_folders(self: &Rc<Self>, container: &GtkBox) {
        for chunk in self.quick_folders.chunks(2) {
            let row = GtkBox::new(Orientation::Horizontal, 5);
            row.set_homogeneous(true);
            for folder in chunk {
                let btn = Button::new();
                btn.add_css_class("ledge-folder-chip");
                let inner = GtkBox::new(Orientation::Horizontal, 6);
                inner.set_halign(Align::Center);
                let icon = Image::from_icon_name(folder.icon_name);
                icon.set_pixel_size(14);
                let lbl = Label::new(Some(&folder.label));
                inner.append(&icon);
                inner.append(&lbl);
                btn.set_child(Some(&inner));
                btn.set_tooltip_text(Some(&format!(
                    "Drop to save into {} or click to open",
                    folder.label
                )));

                let open_path = folder.path.clone();
                btn.connect_clicked(move |_| {
                    open_in_files(Some(&open_path));
                });

                self.attach_folder_drop_target(&btn, folder.label.clone(), folder.path.clone());
                row.append(&btn);
            }
            container.append(&row);
        }
    }

    fn attach_shelf_drop_target(self: &Rc<Self>, widget: &impl IsA<Widget>) {
        let target = DropTarget::new(
            glib::Type::INVALID,
            gdk::DragAction::COPY | gdk::DragAction::MOVE,
        );
        target.set_types(&[
            gdk::FileList::static_type(),
            gdk::Texture::static_type(),
            String::static_type(),
        ]);

        let hover_widget = widget.clone().upcast::<Widget>();
        let hw_enter = hover_widget.clone();
        let c_enter = Rc::clone(self);
        target.connect_enter(move |_, _, _| {
            if c_enter.state.borrow().is_dragging_from_shelf() {
                return gdk::DragAction::empty();
            }
            hw_enter.add_css_class("drop-hover");
            gdk::DragAction::COPY
        });
        let hw_leave = hover_widget.clone();
        target.connect_leave(move |_| {
            hw_leave.remove_css_class("drop-hover");
        });

        let c = Rc::clone(self);
        let hw_drop = hover_widget;
        target.connect_drop(move |_, value, _, _| {
            hw_drop.remove_css_class("drop-hover");
            if c.state.borrow().is_dragging_from_shelf() {
                return false;
            }
            if let Ok(file_list) = value.get::<gdk::FileList>() {
                let mut added = false;
                for file in file_list.files() {
                    if let Some(path) = file.path() {
                        c.add_path_to_shelf(path, false);
                        added = true;
                    }
                }
                return added;
            }
            if let Ok(texture) = value.get::<gdk::Texture>() {
                let png = texture.save_to_png_bytes();
                if let Ok(path) = save_staged_png_bytes(png.as_ref()) {
                    c.add_path_to_shelf(path, true);
                    return true;
                }
                return false;
            }
            if let Ok(text) = value.get::<String>() {
                let uri_paths = extract_file_uri_paths(&text);
                if !uri_paths.is_empty() {
                    for p in uri_paths {
                        c.add_path_to_shelf(p, false);
                    }
                    return true;
                }
                if !text.trim().is_empty() {
                    if let Ok((path, _is_url)) = save_staged_text(&text) {
                        c.add_path_to_shelf(path, true);
                        return true;
                    }
                }
            }
            false
        });
        widget.add_controller(target);
    }

    fn attach_folder_drop_target(
        self: &Rc<Self>,
        widget: &impl IsA<Widget>,
        folder_label: String,
        folder_path: PathBuf,
    ) {
        let target = DropTarget::new(
            glib::Type::INVALID,
            gdk::DragAction::COPY | gdk::DragAction::MOVE,
        );
        target.set_types(&[
            gdk::FileList::static_type(),
            gdk::Texture::static_type(),
            String::static_type(),
        ]);

        let hover_widget = widget.clone().upcast::<Widget>();
        let hw_enter = hover_widget.clone();
        let c_enter = Rc::clone(self);
        target.connect_enter(move |_, _, _| {
            if c_enter.state.borrow().is_dragging_from_shelf() {
                return gdk::DragAction::empty();
            }
            hw_enter.add_css_class("drop-hover");
            gdk::DragAction::COPY
        });
        let hw_leave = hover_widget.clone();
        target.connect_leave(move |_| {
            hw_leave.remove_css_class("drop-hover");
        });

        let c = Rc::clone(self);
        let hw_drop = hover_widget;
        target.connect_drop(move |_, value, _, _| {
            hw_drop.remove_css_class("drop-hover");
            if c.state.borrow().is_dragging_from_shelf() {
                return false;
            }
            let mut saved_count = 0usize;

            if let Ok(file_list) = value.get::<gdk::FileList>() {
                for file in file_list.files() {
                    if let Some(src) = file.path() {
                        if copy_into_folder(&src, &folder_path).is_ok() {
                            saved_count += 1;
                        }
                    }
                }
            } else if let Ok(texture) = value.get::<gdk::Texture>() {
                let png = texture.save_to_png_bytes();
                if let Ok(staged) = save_staged_png_bytes(png.as_ref()) {
                    if copy_into_folder(&staged, &folder_path).is_ok() {
                        saved_count += 1;
                    }
                    cleanup_staged_file(&staged);
                }
            } else if let Ok(text) = value.get::<String>() {
                let uri_paths = extract_file_uri_paths(&text);
                if !uri_paths.is_empty() {
                    for src in uri_paths {
                        if copy_into_folder(&src, &folder_path).is_ok() {
                            saved_count += 1;
                        }
                    }
                } else if !text.trim().is_empty() {
                    if let Ok((staged, _)) = save_staged_text(&text) {
                        if copy_into_folder(&staged, &folder_path).is_ok() {
                            saved_count += 1;
                        }
                        cleanup_staged_file(&staged);
                    }
                }
            }

            if saved_count > 0 {
                c.dispatch(Event::DroppedOnQuickFolder {
                    folder_label: folder_label.clone(),
                    count: saved_count,
                });
                true
            } else {
                false
            }
        });
        widget.add_controller(target);
    }

    fn render(self: &Rc<Self>) {
        let (items, filter, pinned, is_drag_auto, internal_drag_active, can_undo, undo_tip) = {
            let st = self.state.borrow();
            (
                st.items.clone(),
                st.filter,
                st.is_pinned(),
                st.is_drag_auto(),
                st.internal_drag_active,
                st.can_undo(),
                st.undo_tooltip(),
            )
        };
        let notifs = self.notifications.borrow().clone();
        let now = now_unix_secs();

        // Header badges & controls
        if items.is_empty() {
            self.badge_label.set_visible(false);
            self.clear_button.set_visible(false);
        } else {
            self.badge_label.set_text(&format!("{} held", items.len()));
            self.badge_label.set_visible(true);
            self.clear_button.set_visible(true);
        }
        self.undo_button.set_visible(can_undo);
        if let Some(tip) = undo_tip {
            self.undo_button.set_tooltip_text(Some(&tip));
        }
        if notifs.is_empty() {
            self.notif_badge_label.set_visible(false);
        } else {
            let label = if notifs.len() == 1 {
                "1 notif".to_string()
            } else {
                format!("{} notifs", notifs.len())
            };
            self.notif_badge_label.set_text(&label);
            self.notif_badge_label.set_visible(true);
        }

        // Never rebuild notifications/shelf/recent child widgets while an internal DragSource is
        // active: destroying the dragged widget cancels the drag, and resizing while tucked can
        // cause GtkWindow to overwrite our empty click-through input region mid-drag.
        if internal_drag_active {
            return;
        }

        // Render live GNOME notifications section (hidden during active drag so drop targets stay top-most)
        clear_box(&self.notif_list_box);
        if !notifs.is_empty() && !is_drag_auto {
            for n in &notifs {
                let card = self.build_notification_card(n, now);
                self.notif_list_box.append(&card);
            }
            self.notif_section.set_visible(true);
            self.notif_sep.set_visible(true);
        } else {
            self.notif_section.set_visible(false);
            self.notif_sep.set_visible(false);
        }
        if pinned {
            self.pin_button.add_css_class("pinned");
        } else {
            self.pin_button.remove_css_class("pinned");
        }

        // Filter tabs active styling
        for (f, btn) in &self.filter_buttons {
            if *f == filter {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }

        // Render shelf items
        clear_box(&self.shelf_box);
        if items.is_empty() {
            let dropzone = GtkBox::new(Orientation::Vertical, 4);
            dropzone.add_css_class("ledge-dropzone");
            dropzone.set_halign(Align::Fill);

            let icon = Image::from_icon_name("document-send-symbolic");
            icon.set_pixel_size(22);
            icon.set_opacity(0.65);

            let title = Label::new(Some("Drop files, images, or text here"));
            title.add_css_class("ledge-drop-title");

            let hint = Label::new(Some("Hold while switching apps, then drag out"));
            hint.add_css_class("ledge-drop-hint");

            dropzone.append(&icon);
            dropzone.append(&title);
            dropzone.append(&hint);
            self.shelf_box.append(&dropzone);
        } else {
            if items.len() > 1 {
                let all_paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
                let all_ids: Vec<u64> = items.iter().map(|i| i.id).collect();
                let bar = GtkBox::new(Orientation::Horizontal, 6);
                bar.add_css_class("ledge-drag-all");
                let icon = Image::from_icon_name("edit-copy-symbolic");
                icon.set_pixel_size(14);
                let label = Label::new(Some(&format!("Drag all {} items", items.len())));
                label.add_css_class("ledge-drag-all-label");
                label.set_hexpand(true);
                label.set_halign(Align::Start);
                let grip = Image::from_icon_name("list-drag-handle-symbolic");
                grip.set_pixel_size(14);
                bar.append(&icon);
                bar.append(&label);
                bar.append(&grip);
                self.attach_drag_source(&bar, all_paths, None, InternalDragSource::Shelf(all_ids));
                self.shelf_box.append(&bar);
            }

            for item in &items {
                let card = self.build_shelf_card(item);
                self.shelf_box.append(&card);
            }
        }

        // Render recent files
        clear_box(&self.recent_box);
        let recent_entries = self.recent_entries.borrow();
        let filtered = filter_recent(&recent_entries, filter, MAX_RECENT_VISIBLE);

        if filtered.is_empty() {
            let empty = Label::new(Some("No recent files in this folder"));
            empty.add_css_class("ledge-empty-recent");
            empty.set_halign(Align::Start);
            self.recent_box.append(&empty);
        } else {
            for entry in filtered {
                let row = self.build_recent_row(entry, now);
                self.recent_box.append(&row);
            }
        }
    }

    fn build_notification_card(self: &Rc<Self>, notif: &NotificationItem, now_secs: u64) -> GtkBox {
        let card = GtkBox::new(Orientation::Horizontal, 8);
        card.add_css_class("ledge-notif-card");

        let main_btn = Button::new();
        main_btn.add_css_class("ledge-notif-main");
        main_btn.set_hexpand(true);

        let main_row = GtkBox::new(Orientation::Horizontal, 8);
        let icon_box = GtkBox::new(Orientation::Horizontal, 0);
        icon_box.add_css_class("ledge-notif-icon-box");
        icon_box.set_size_request(28, 28);
        icon_box.set_valign(Align::Center);
        icon_box.set_halign(Align::Start);
        icon_box.set_hexpand(false);
        icon_box.set_hexpand_set(true);
        let icon = Image::from_icon_name(&notif.icon_name);
        icon.set_pixel_size(15);
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        icon_box.append(&icon);
        main_row.append(&icon_box);

        let text_col = GtkBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);
        text_col.set_valign(Align::Center);

        let top_line = GtkBox::new(Orientation::Horizontal, 6);
        let title_text = if notif.title.is_empty() {
            notif.app_name.as_str()
        } else {
            notif.title.as_str()
        };
        let title_lbl = Label::new(Some(title_text));
        title_lbl.add_css_class("ledge-item-name");
        title_lbl.set_halign(Align::Start);
        title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        let age = format_relative_age(now_secs.saturating_sub(notif.timestamp_secs));
        let meta_text = if notif.app_name.is_empty() || notif.app_name == title_text {
            age
        } else {
            format!("{} · {}", notif.app_name, age)
        };
        let meta_lbl = Label::new(Some(&meta_text));
        meta_lbl.add_css_class("ledge-notif-meta");
        meta_lbl.set_halign(Align::Start);
        meta_lbl.set_hexpand(true);
        meta_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        top_line.append(&title_lbl);
        top_line.append(&meta_lbl);
        text_col.append(&top_line);

        if !notif.body.trim().is_empty() {
            let one_line = notif.body.replace('\n', " ");
            let body_lbl = Label::new(Some(&one_line));
            body_lbl.add_css_class("ledge-notif-body");
            body_lbl.set_halign(Align::Start);
            body_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text_col.append(&body_lbl);
        }

        main_row.append(&text_col);
        main_btn.set_child(Some(&main_row));
        {
            let id = notif.id.clone();
            let c = Rc::clone(self);
            main_btn.connect_clicked(move |_| {
                activate_notification(&id);
                c.notifications.borrow_mut().retain(|item| item.id != id);
                c.dispatch(Event::HideRequested);
                c.render();
            });
        }
        card.append(&main_btn);

        let dismiss_btn = Button::from_icon_name("window-close-symbolic");
        dismiss_btn.add_css_class("ledge-icon-btn");
        dismiss_btn.set_valign(Align::Center);
        dismiss_btn.set_tooltip_text(Some("Dismiss notification"));
        {
            let id = notif.id.clone();
            let c = Rc::clone(self);
            dismiss_btn.connect_clicked(move |_| {
                dismiss_notification(&id);
                c.notifications.borrow_mut().retain(|item| item.id != id);
                c.render();
            });
        }
        card.append(&dismiss_btn);

        card
    }

    fn build_shelf_card(self: &Rc<Self>, item: &ShelfItem) -> GtkBox {
        let card = GtkBox::new(Orientation::Horizontal, 8);
        card.add_css_class("ledge-card");

        let thumb = self.build_thumbnail(&item.path, item.kind, item.size_bytes, 0);
        card.append(&thumb.widget);

        let text_col = GtkBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);
        text_col.set_valign(Align::Center);

        let name_lbl = Label::new(Some(&item.display_name));
        name_lbl.add_css_class("ledge-item-name");
        name_lbl.set_halign(Align::Start);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        name_lbl.set_max_width_chars(24);

        let sub_lbl = Label::new(Some(&item.subtitle));
        sub_lbl.add_css_class("ledge-item-sub");
        sub_lbl.set_halign(Align::Start);
        sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        text_col.append(&name_lbl);
        text_col.append(&sub_lbl);
        card.append(&text_col);

        let copy_btn = Button::from_icon_name("edit-copy-symbolic");
        copy_btn.add_css_class("ledge-icon-btn");
        copy_btn.set_valign(Align::Center);
        copy_btn.set_tooltip_text(Some("Copy file"));
        {
            let p = item.path.clone();
            let c = Rc::clone(self);
            copy_btn.connect_clicked(move |btn| {
                copy_file_to_clipboard(btn, &p);
                c.show_toast("Copied to clipboard");
            });
        }

        let reveal_btn = Button::from_icon_name("folder-open-symbolic");
        reveal_btn.add_css_class("ledge-icon-btn");
        reveal_btn.set_valign(Align::Center);
        reveal_btn.set_tooltip_text(Some("Reveal in Files"));
        {
            let p = item.path.clone();
            reveal_btn.connect_clicked(move |_| {
                reveal_in_files(&p);
            });
        }

        let rm_btn = Button::from_icon_name("window-close-symbolic");
        rm_btn.add_css_class("ledge-icon-btn");
        rm_btn.set_valign(Align::Center);
        rm_btn.set_tooltip_text(Some("Remove from shelf"));
        {
            let c = Rc::clone(self);
            let id = item.id;
            rm_btn.connect_clicked(move |_| {
                c.dispatch(Event::ItemRemoved(id));
            });
        }

        card.append(&copy_btn);
        card.append(&reveal_btn);
        card.append(&rm_btn);

        self.attach_drag_source(
            &card,
            vec![item.path.clone()],
            thumb.texture,
            InternalDragSource::Shelf(vec![item.id]),
        );
        card
    }

    fn build_recent_row(self: &Rc<Self>, entry: &RecentEntry, now_secs: u64) -> GtkBox {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.add_css_class("ledge-recent-row");

        let thumb = self.build_thumbnail(&entry.path, entry.kind, entry.size_bytes, entry.modified_secs);
        row.append(&thumb.widget);

        let text_col = GtkBox::new(Orientation::Vertical, 1);
        text_col.set_hexpand(true);
        text_col.set_valign(Align::Center);

        let name_lbl = Label::new(Some(&entry.display_name));
        name_lbl.add_css_class("ledge-item-name");
        name_lbl.set_halign(Align::Start);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        name_lbl.set_max_width_chars(30);

        let age = format_relative_age(now_secs.saturating_sub(entry.modified_secs));
        let sub_text = match entry.size_bytes {
            Some(sz) => format!("{} · {} · {}", entry.source.label(), age, format_size(sz)),
            None => format!("{} · {}", entry.source.label(), age),
        };
        let sub_lbl = Label::new(Some(&sub_text));
        sub_lbl.add_css_class("ledge-item-sub");
        sub_lbl.set_halign(Align::Start);
        sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        text_col.append(&name_lbl);
        text_col.append(&sub_lbl);
        row.append(&text_col);

        let park_btn = Button::from_icon_name("list-add-symbolic");
        park_btn.add_css_class("ledge-icon-btn");
        park_btn.set_valign(Align::Center);
        park_btn.set_tooltip_text(Some("Hold on shelf"));
        {
            let c = Rc::clone(self);
            let p = entry.path.clone();
            park_btn.connect_clicked(move |_| {
                c.add_path_to_shelf(p.clone(), false);
            });
        }

        let reveal_btn = Button::from_icon_name("folder-open-symbolic");
        reveal_btn.add_css_class("ledge-icon-btn");
        reveal_btn.set_valign(Align::Center);
        reveal_btn.set_tooltip_text(Some("Reveal in Files"));
        {
            let p = entry.path.clone();
            reveal_btn.connect_clicked(move |_| {
                reveal_in_files(&p);
            });
        }

        row.append(&park_btn);
        row.append(&reveal_btn);

        self.attach_drag_source(
            &row,
            vec![entry.path.clone()],
            thumb.texture,
            InternalDragSource::Recent,
        );
        row
    }

    fn build_thumbnail(
        &self,
        path: &Path,
        kind: ItemKind,
        size_bytes: Option<u64>,
        mtime: u64,
    ) -> ThumbResult {
        let frame = GtkBox::new(Orientation::Horizontal, 0);
        frame.add_css_class("ledge-thumb-box");
        frame.set_size_request(34, 34);
        frame.set_valign(Align::Center);
        frame.set_halign(Align::Start);
        frame.set_hexpand(false);
        frame.set_hexpand_set(true);
        frame.set_overflow(Overflow::Hidden);

        if kind.is_image() && size_bytes.unwrap_or(0) <= MAX_THUMB_BYTES {
            let key = (path.to_path_buf(), mtime);
            let cached = self.thumb_cache.borrow().get(&key).cloned();
            let texture = cached.or_else(|| {
                let tex = load_thumbnail_texture(path)?;
                self.thumb_cache.borrow_mut().insert(key, tex.clone());
                Some(tex)
            });

            if let Some(tex) = texture {
                let overlay = gtk4::Overlay::new();
                overlay.set_overflow(Overflow::Hidden);
                let base = GtkBox::new(Orientation::Horizontal, 0);
                base.set_size_request(34, 34);
                overlay.set_child(Some(&base));

                let pic = Picture::for_paintable(&tex);
                pic.set_content_fit(ContentFit::Cover);
                pic.set_can_shrink(true);
                overlay.add_overlay(&pic);

                frame.append(&overlay);
                return ThumbResult {
                    widget: frame,
                    texture: Some(tex),
                };
            }
        }

        let icon = Image::from_icon_name(kind.icon_name());
        icon.set_pixel_size(18);
        icon.set_hexpand(true);
        icon.set_vexpand(true);
        frame.append(&icon);
        ThumbResult {
            widget: frame,
            texture: None,
        }
    }

    fn attach_drag_source(
        self: &Rc<Self>,
        widget: &impl IsA<Widget>,
        paths: Vec<PathBuf>,
        icon_texture: Option<gdk::Texture>,
        source: InternalDragSource,
    ) {
        let drag_source = gtk4::DragSource::new();
        drag_source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);

        drag_source.connect_prepare(move |_src, _x, _y| {
            let files: Vec<gio::File> = paths
                .iter()
                .filter(|p| p.exists())
                .map(gio::File::for_path)
                .collect();
            if files.is_empty() {
                return None;
            }
            let list = gdk::FileList::from_array(&files);
            Some(gdk::ContentProvider::for_value(&list.to_value()))
        });

        let drop_performed = Rc::new(Cell::new(false));
        let cancelled = Rc::new(Cell::new(false));

        let c_begin = Rc::clone(self);
        let dp_begin = Rc::clone(&drop_performed);
        let cn_begin = Rc::clone(&cancelled);
        drag_source.connect_drag_begin(move |_src, drag| {
            dp_begin.set(false);
            cn_begin.set(false);
            let dp_sig = Rc::clone(&dp_begin);
            drag.connect_drop_performed(move |_| {
                dp_sig.set(true);
            });
            c_begin.dispatch(Event::InternalDragStarted(source.clone()));
            if let Some(tex) = &icon_texture {
                set_scaled_drag_icon(drag, tex);
            }
        });

        let cn_cancel = Rc::clone(&cancelled);
        drag_source.connect_drag_cancel(move |_src, _drag, _reason| {
            cn_cancel.set(true);
            false
        });

        let c_end = Rc::clone(self);
        let dp_end = Rc::clone(&drop_performed);
        let cn_end = Rc::clone(&cancelled);
        drag_source.connect_drag_end(move |_src, drag, _delete| {
            let succeeded =
                dp_end.get() || (!cn_end.get() && !drag.selected_action().is_empty());
            c_end.dispatch(Event::InternalDragEnded { succeeded });
        });

        widget.add_controller(drag_source);
    }
}

struct ThumbResult {
    widget: GtkBox,
    texture: Option<gdk::Texture>,
}

fn load_thumbnail_texture(path: &Path) -> Option<gdk::Texture> {
    if let Ok(pb) = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(
        path,
        THUMB_DECODE_MAX_PX,
        THUMB_DECODE_MAX_PX,
        true,
    ) {
        let pb = pb.apply_embedded_orientation().unwrap_or(pb);
        if let Some(tex) = texture_from_pixbuf(&pb) {
            return Some(tex);
        }
    }
    let gfile = gio::File::for_path(path);
    gdk::Texture::from_file(&gfile).ok()
}

fn texture_from_pixbuf(pb: &gtk4::gdk_pixbuf::Pixbuf) -> Option<gdk::Texture> {
    let w = pb.width();
    let h = pb.height();
    if w <= 0 || h <= 0 {
        return None;
    }
    if pb.colorspace() == gtk4::gdk_pixbuf::Colorspace::Rgb && pb.bits_per_sample() == 8 {
        let format = match (pb.n_channels(), pb.has_alpha()) {
            (4, true) => Some(gdk::MemoryFormat::R8g8b8a8),
            (4, false) => Some(gdk::MemoryFormat::R8g8b8x8),
            (3, false) => Some(gdk::MemoryFormat::R8g8b8),
            _ => None,
        };
        if let Some(fmt) = format {
            let bytes = pb.read_pixel_bytes();
            return Some(
                gdk::MemoryTexture::new(w, h, fmt, &bytes, pb.rowstride() as usize).upcast(),
            );
        }
    }
    #[allow(deprecated)]
    Some(gdk::Texture::for_pixbuf(pb))
}

fn set_scaled_drag_icon(drag: &gdk::Drag, tex: &gdk::Texture) {
    let (w, h) = fit_drag_icon_size(tex.width(), tex.height(), DRAG_ICON_MAX_PX);
    // Use Overlay with an explicit base size so GtkDragIcon's natural size stays strictly clamped
    // to (w, h) logical px while rendering the 2x-decoded texture crisply on HiDPI displays.
    let overlay = gtk4::Overlay::new();
    overlay.add_css_class("ledge-drag-preview");
    overlay.set_overflow(Overflow::Hidden);

    let base = GtkBox::new(Orientation::Horizontal, 0);
    base.set_size_request(w, h);
    overlay.set_child(Some(&base));

    let pic = Picture::for_paintable(tex);
    pic.set_content_fit(ContentFit::Cover);
    pic.set_can_shrink(true);
    overlay.add_overlay(&pic);

    let drag_icon = gtk4::DragIcon::for_drag(drag);
    drag_icon.set_child(Some(&overlay));
    drag.set_hotspot(w / 2, h / 2);
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn load_css() {
    let provider = CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn extract_file_uri_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("file://") {
            let gfile = gio::File::for_uri(trimmed);
            if let Some(p) = gfile.path() {
                if p.exists() {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn copy_file_to_clipboard(widget: &impl IsA<Widget>, path: &Path) {
    let gfile = gio::File::for_path(path);
    let list = gdk::FileList::from_array(&[gfile]);
    let provider = gdk::ContentProvider::for_value(&list.to_value());
    let _ = widget.clipboard().set_content(Some(&provider));
}

fn open_in_files(path: Option<&Path>) {
    let mut cmd = Command::new("nautilus");
    if let Some(p) = path {
        cmd.arg(p);
    }
    let _ = cmd.spawn();
}

fn reveal_in_files(path: &Path) {
    let uri = gio::File::for_path(path).uri().to_string();
    if let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        let uris: Vec<&str> = vec![uri.as_str()];
        let params = (uris, "").to_variant();
        let res = conn.call_sync(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1",
            "ShowItems",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
        );
        if res.is_ok() {
            return;
        }
    }
    let fallback = path.parent().unwrap_or(path);
    open_in_files(Some(fallback));
}
