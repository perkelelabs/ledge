# ledge

Floating drop shelf and quick recent-files tray for GNOME on Wayland, plus always-reachable Files in `Cmd+Tab`.

## What it does

- **App -> Out (automatic drag shelf):** When you start dragging a file, browser image, screenshot, or text snippet, the GNOME Shell extension detects the Wayland drag via `Meta.Dnd` and drops Ledge down from the top-center date & clock bar without stealing focus.
  - Drop onto the **shelf** to park one or more items while you switch apps or workspaces, then drag individual items or **Drag all** straight into the destination app.
  - Drop onto a **quick folder chip** (`Downloads`, `Desktop`, `Projects`, `Home`) to copy/save immediately without opening Files.
- **Live GNOME Notifications right in Ledge:** Hovering the date & clock drops Ledge down with all current GNOME `MessageTray` notifications right at the top (click to open/focus the app, `x` or **Clear all** to dismiss in GNOME too; hidden during active drags so drop targets stay top-most). Clicking the date & clock still opens GNOME's calendar in 1 click, or click the calendar icon in Ledge's header.
- **Files -> App (automatic clock hover):** Move the pointer onto the top-center date & clock bar (~160 ms) and Ledge drops down automatically right underneath it (without clicking, and hides immediately if you click the clock for calendar/notifications). Grab thumbnails from **Recent** (`Downloads`, `Desktop`, `Screenshots`) or held items and drag straight into Firefox, Telegram, PowerNote, or any app underneath; Ledge glides back up when you finish. (`Opt+L` also works as an optional shortcut.)
- **Always-in-Cmd+Tab Files:** The GNOME Shell extension keeps GNOME Files (`org.gnome.Nautilus.desktop`) permanently present in `Cmd+Tab`, even when all Files windows are closed, and opens a window immediately when selected.

## Architecture

- **Rust + GTK4 (`src/`):** Native Wayland drag-and-drop (`gtk::DropTarget` + `gtk::DragSource`), pure hardware-free state machine (`src/core.rs`) with unit tests, recent-file scanner (`src/recent.rs`), and staged-item manager (`src/staging.rs`).
- **GNOME Shell extension (`gnome-extension/ledge@perkelelabs.com/`):** Bridges `Meta.Dnd` (`dnd-enter` / `dnd-leave`) over D-Bus, docks Ledge flush under the top-center date & clock bar (always-on-top and sticky across workspaces), adds a center-bar indicator next to the clock with held-item badge, excludes Ledge from `Cmd+Tab`, and keeps Files pinned in `Cmd+Tab`.
- **Podman build:** Compiles and tests inside a Fedora 45 container (`localhost/ledge-builder:f45`) using named volumes `ledge-cargo-home` and `ledge-target`.

## Build & Install

```sh
./scripts/build.sh test
./install.sh
```

On Wayland, log out and back in once after installing the GNOME Shell extension for the first time so GNOME Shell loads `ledge@perkelelabs.com`.

## CLI

```sh
ledge --daemon     # run warm in the background (used by systemd unit)
ledge toggle       # toggle the floating shelf
ledge show         # show the shelf
ledge hide         # hide the shelf
ledge add FILE...  # park one or more files onto the shelf and show it
```
