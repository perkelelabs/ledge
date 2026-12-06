use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;

use crate::core::{sort_notifications, NotificationItem};

const SHELL_BUS_NAME: &str = "org.gnome.Shell";
const BRIDGE_PATH: &str = "/com/perkelelabs/LedgeBridge";
const BRIDGE_IFACE: &str = "com.perkelelabs.LedgeBridge";

pub fn fetch_notifications() -> Vec<NotificationItem> {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return Vec::new();
    };
    let Ok(reply) = conn.call_sync(
        Some(SHELL_BUS_NAME),
        BRIDGE_PATH,
        BRIDGE_IFACE,
        "GetNotifications",
        None,
        Some(glib::VariantTy::new("(a(sssssx))").unwrap()),
        gio::DBusCallFlags::NONE,
        500,
        gio::Cancellable::NONE,
    ) else {
        return Vec::new();
    };

    let Some((rows,)) = reply.get::<(Vec<(String, String, String, String, String, i64)>,)>() else {
        return Vec::new();
    };

    let items = rows
        .into_iter()
        .map(
            |(id, app_name, icon_name, title, body, ts)| NotificationItem {
                id,
                app_name,
                icon_name: if icon_name.is_empty() {
                    "preferences-system-notifications-symbolic".to_string()
                } else {
                    icon_name
                },
                title,
                body,
                timestamp_secs: ts.max(0) as u64,
            },
        )
        .collect();
    sort_notifications(items)
}

pub fn activate_notification(id: &str) {
    call_bridge_str("ActivateNotification", id);
}

pub fn dismiss_notification(id: &str) {
    call_bridge_str("DismissNotification", id);
}

pub fn clear_notifications() {
    call_bridge_empty("ClearNotifications");
}

pub fn open_calendar() {
    call_bridge_empty("OpenCalendar");
}

pub fn subscribe_notifications_changed<F: Fn() + 'static>(
    on_change: F,
) -> Option<gio::SignalSubscriptionId> {
    let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let sub = conn.signal_subscribe(
        Some(SHELL_BUS_NAME),
        Some(BRIDGE_IFACE),
        Some("NotificationsChanged"),
        Some(BRIDGE_PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |_conn, _sender, _path, _iface, _signal, _params| {
            on_change();
        },
    );
    Some(sub)
}

fn call_bridge_str(method: &str, arg: &str) {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    let params = (arg,).to_variant();
    let _ = conn.call_sync(
        Some(SHELL_BUS_NAME),
        BRIDGE_PATH,
        BRIDGE_IFACE,
        method,
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        500,
        gio::Cancellable::NONE,
    );
}

fn call_bridge_empty(method: &str) {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    let _ = conn.call_sync(
        Some(SHELL_BUS_NAME),
        BRIDGE_PATH,
        BRIDGE_IFACE,
        method,
        None,
        None,
        gio::DBusCallFlags::NONE,
        500,
        gio::Cancellable::NONE,
    );
}
