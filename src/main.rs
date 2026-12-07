mod core;
mod notifications;
mod recent;
mod staging;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Application;

use crate::core::Event;
use crate::ui::LedgeController;

const APP_ID: &str = "com.perkelelabs.Ledge";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();

    // Forward quick CLI commands to the running daemon when invoked directly.
    if let Some(cmd) = args.get(1).map(|s| s.as_str()) {
        if matches!(
            cmd,
            "toggle"
                | "show"
                | "hide"
                | "drag-enter"
                | "drag-leave"
                | "hover-enter"
                | "hover-leave"
                | "internal-drag-out"
                | "undo"
        ) {
            if activate_remote_action(cmd) {
                return glib::ExitCode::SUCCESS;
            }
        }
    }

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let controller: Rc<RefCell<Option<Rc<LedgeController>>>> = Rc::new(RefCell::new(None));
    let hold_guard: Rc<RefCell<Option<gio::ApplicationHoldGuard>>> = Rc::new(RefCell::new(None));

    // Register GApplication actions exposed automatically on D-Bus at /com/perkelelabs/Ledge.
    {
        let ctrl_ref = Rc::clone(&controller);
        let toggle = gio::SimpleAction::new("toggle", None);
        toggle.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::ToggleRequested);
            }
        });
        app.add_action(&toggle);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let show = gio::SimpleAction::new("show", None);
        show.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::ShowRequested);
            }
        });
        app.add_action(&show);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let hide = gio::SimpleAction::new("hide", None);
        hide.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::HideRequested);
            }
        });
        app.add_action(&hide);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let drag_enter = gio::SimpleAction::new("drag-enter", None);
        drag_enter.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::ExternalDragStarted);
            }
        });
        app.add_action(&drag_enter);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let drag_leave = gio::SimpleAction::new("drag-leave", None);
        drag_leave.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::ExternalDragEnded);
            }
        });
        app.add_action(&drag_leave);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let hover_enter = gio::SimpleAction::new("hover-enter", None);
        hover_enter.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::HoverEntered);
            }
        });
        app.add_action(&hover_enter);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let hover_leave = gio::SimpleAction::new("hover-leave", None);
        hover_leave.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::HoverLeft);
            }
        });
        app.add_action(&hover_leave);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let internal_drag_out = gio::SimpleAction::new("internal-drag-out", None);
        internal_drag_out.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::InternalDragLeftWindow);
            }
        });
        app.add_action(&internal_drag_out);
    }
    {
        let ctrl_ref = Rc::clone(&controller);
        let undo = gio::SimpleAction::new("undo", None);
        undo.connect_activate(move |_, _| {
            if let Some(c) = ctrl_ref.borrow().as_ref() {
                c.dispatch(Event::UndoRequested);
            }
        });
        app.add_action(&undo);
    }

    // Stateful actions read by the GNOME Shell extension for badge, drag-out tucking, and pin state.
    let item_count = gio::SimpleAction::new_stateful("item-count", None, &0i32.to_variant());
    app.add_action(&item_count);
    let internal_drag_state =
        gio::SimpleAction::new_stateful("internal-drag", None, &false.to_variant());
    app.add_action(&internal_drag_state);
    let pinned_state = gio::SimpleAction::new_stateful("pinned", None, &false.to_variant());
    app.add_action(&pinned_state);

    {
        let ctrl_ref = Rc::clone(&controller);
        let hold_ref = Rc::clone(&hold_guard);
        app.connect_startup(move |app| {
            // Keep daemon alive even when window is hidden.
            *hold_ref.borrow_mut() = Some(app.hold());
            let ctrl = LedgeController::new(app);
            *ctrl_ref.borrow_mut() = Some(ctrl);
        });
    }

    {
        let ctrl_ref = Rc::clone(&controller);
        app.connect_command_line(move |_app, cmdline| {
            let cli_args: Vec<String> = cmdline
                .arguments()
                .into_iter()
                .filter_map(|os| os.into_string().ok())
                .collect();

            if let Some(c) = ctrl_ref.borrow().as_ref() {
                match cli_args.get(1).map(|s| s.as_str()) {
                    Some("--daemon") => {
                        // Start warm in background without popping open immediately.
                    }
                    Some("hide") => c.dispatch(Event::HideRequested),
                    Some("show") => c.dispatch(Event::ShowRequested),
                    Some("drag-enter") => c.dispatch(Event::ExternalDragStarted),
                    Some("drag-leave") => c.dispatch(Event::ExternalDragEnded),
                    Some("hover-enter") => c.dispatch(Event::HoverEntered),
                    Some("hover-leave") => c.dispatch(Event::HoverLeft),
                    Some("internal-drag-out") => c.dispatch(Event::InternalDragLeftWindow),
                    Some("undo") => c.dispatch(Event::UndoRequested),
                    Some("add") => {
                        for raw in cli_args.iter().skip(2) {
                            let p = PathBuf::from(raw);
                            let resolved = if p.is_absolute() {
                                p
                            } else {
                                cmdline
                                    .cwd()
                                    .map(|cwd| cwd.join(&p))
                                    .unwrap_or(p)
                            };
                            c.add_path_to_shelf(resolved, false);
                        }
                        c.dispatch(Event::ShowRequested);
                    }
                    Some("snapshot") => {
                        if let Some(out) = cli_args.get(2) {
                            let with_demo_notifs =
                                cli_args.iter().skip(3).any(|s| s == "--demo-notifs");
                            let with_demo_undo =
                                cli_args.iter().skip(3).any(|s| s == "--demo-undo");
                            c.render_snapshot_to_png(
                                PathBuf::from(out),
                                with_demo_notifs,
                                with_demo_undo,
                            );
                        }
                    }
                    Some("clear") => {
                        c.dispatch(Event::ShelfCleared);
                    }
                    Some("toggle") | None => c.dispatch(Event::ToggleRequested),
                    Some(other) => {
                        eprintln!(
                            "Usage: ledge [--daemon | toggle | show | hide | add <path>...]\nUnknown command: {}",
                            other
                        );
                    }
                }
            }
            glib::ExitCode::SUCCESS.into()
        });
    }

    app.run()
}

fn activate_remote_action(action_name: &str) -> bool {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let empty_params: Vec<glib::Variant> = Vec::new();
    let empty_platform: std::collections::HashMap<&str, glib::Variant> =
        std::collections::HashMap::new();
    let args = (action_name, empty_params, empty_platform).to_variant();
    conn.call_sync(
        Some(APP_ID),
        "/com/perkelelabs/Ledge",
        "org.freedesktop.Application",
        "ActivateAction",
        Some(&args),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        500,
        gio::Cancellable::NONE,
    )
    .is_ok()
}
