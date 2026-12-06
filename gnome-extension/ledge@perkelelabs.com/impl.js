import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as AltTab from 'resource:///org/gnome/shell/ui/altTab.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as SwitcherPopup from 'resource:///org/gnome/shell/ui/switcherPopup.js';

const LEDGE_APP_ID = 'com.perkelelabs.Ledge';
const LEDGE_OBJ_PATH = '/com/perkelelabs/Ledge';
const BRIDGE_DBUS_PATH = '/com/perkelelabs/LedgeBridge';
const NAUTILUS_ID = 'org.gnome.Nautilus.desktop';
const HOVER_OPEN_DELAY_MS = 160;

const BRIDGE_IFACE_XML = `
<node>
  <interface name="com.perkelelabs.LedgeBridge">
    <method name="GetNotifications">
      <arg type="a(sssssx)" direction="out" name="notifications"/>
    </method>
    <method name="ActivateNotification">
      <arg type="s" direction="in" name="id"/>
    </method>
    <method name="DismissNotification">
      <arg type="s" direction="in" name="id"/>
    </method>
    <method name="ClearNotifications"/>
    <method name="OpenCalendar"/>
    <signal name="NotificationsChanged"/>
  </interface>
</node>
`;

function isLedgeWindow(window) {
    if (!window)
        return false;
    const wmClass = (window.get_wm_class() ?? '').toLowerCase();
    const wmInstance = (window.get_wm_class_instance() ?? '').toLowerCase();
    return wmClass === LEDGE_APP_ID.toLowerCase() ||
        wmClass === 'ledge' ||
        wmInstance === 'ledge' ||
        wmInstance === LEDGE_APP_ID.toLowerCase();
}

function dockedPosition(frame, workArea) {
    const x = workArea.x + Math.round((workArea.width - frame.width) / 2);
    const y = workArea.y;
    return {x, y};
}

function resolveIconName(notification, source) {
    for (const icon of [notification?.gicon, source?.icon]) {
        if (icon instanceof Gio.ThemedIcon) {
            const names = icon.get_names?.() ?? [];
            if (names.length > 0 && names[0])
                return names[0];
        }
    }
    if (notification?.iconName)
        return notification.iconName;
    if (source?.iconName)
        return source.iconName;
    return 'preferences-system-notifications-symbolic';
}

export class LedgeImpl {
    constructor(extension) {
        this._extension = extension;
        this.uuid = extension.uuid;
    }

    enable() {
        this._shownWindow = null;
        this._heldCount = 0;
        this._hoverOpenTimeoutId = 0;
        this._nextNotifSeq = 1;
        this._notifById = new Map();
        this._idByNotif = new Map();
        this._trackedSources = new Set();

        this._installClockBadge();
        this._connectClockHover();
        this._connectDnd();
        this._connectWindowManager();
        this._watchActionGroup();
        this._watchNotifications();
        this._exportBridge();
        this._patchAppSwitcher();
    }

    disable() {
        this._cancelHoverTimer();
        this._unpatchAppSwitcher();
        this._unexportBridge();
        this._unwatchNotifications();
        this._unwatchActionGroup();
        this._unfollowWindow();
        this._disconnectClockHover();

        if (this._mapId) {
            global.window_manager.disconnect(this._mapId);
            this._mapId = 0;
        }
        if (this._dnd && this._dndEnterId) {
            this._dnd.disconnect(this._dndEnterId);
            this._dndEnterId = 0;
        }
        if (this._dnd && this._dndLeaveId) {
            this._dnd.disconnect(this._dndLeaveId);
            this._dndLeaveId = 0;
        }
        this._dnd = null;

        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
        this._badgeLabel = null;
    }

    // Minimal badge next to the date & clock, visible only when items are held on Ledge.
    _installClockBadge() {
        this._indicator = new PanelMenu.Button(0.5, 'Ledge', true);
        this._indicator.visible = false;

        this._badgeLabel = new St.Label({
            text: '',
            style_class: 'ledge-panel-badge',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._indicator.add_child(this._badgeLabel);

        this._indicator.connect('notify::hover', () => {
            if (this._indicator.hover)
                this._onClockHoverEnter();
            else
                this._onClockHoverLeave();
        });
        this._indicator.connect('button-press-event', () => {
            this._activateLedge('toggle');
            return Clutter.EVENT_STOP;
        });

        Main.panel.addToStatusArea(this.uuid, this._indicator, 1, 'center');
    }

    _connectClockHover() {
        this._dateMenu = Main.panel.statusArea?.dateMenu ?? null;
        if (!this._dateMenu)
            return;

        this._dateHoverId = this._dateMenu.connect('notify::hover', () => {
            if (this._dateMenu.hover)
                this._onClockHoverEnter();
            else
                this._onClockHoverLeave();
        });

        // Clicking the date/clock immediately dismisses Ledge and lets GNOME open the calendar on 1 click.
        this._datePressId = this._dateMenu.connect('button-press-event', () => {
            this._cancelHoverTimer();
            this._activateLedge('hide');
            return Clutter.EVENT_PROPAGATE;
        });

        if (this._dateMenu.menu) {
            this._dateMenuOpenId = this._dateMenu.menu.connect(
                'open-state-changed',
                (_menu, isOpen) => {
                    if (isOpen) {
                        this._cancelHoverTimer();
                        this._activateLedge('hide');
                    }
                }
            );
        }
    }

    _disconnectClockHover() {
        if (this._dateMenu && this._dateHoverId) {
            this._dateMenu.disconnect(this._dateHoverId);
            this._dateHoverId = 0;
        }
        if (this._dateMenu && this._datePressId) {
            this._dateMenu.disconnect(this._datePressId);
            this._datePressId = 0;
        }
        if (this._dateMenu?.menu && this._dateMenuOpenId) {
            this._dateMenu.menu.disconnect(this._dateMenuOpenId);
            this._dateMenuOpenId = 0;
        }
        this._dateMenu = null;
    }

    _onClockHoverEnter() {
        if (Main.overview.visible || this._dateMenu?.menu?.isOpen)
            return;
        this._cancelHoverTimer();
        this._hoverOpenTimeoutId = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT,
            HOVER_OPEN_DELAY_MS,
            () => {
                this._hoverOpenTimeoutId = 0;
                const stillHovering = Boolean(this._dateMenu?.hover || this._indicator?.hover);
                if (stillHovering && !Main.overview.visible && !this._dateMenu?.menu?.isOpen)
                    this._activateLedge('hover-enter');
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    _onClockHoverLeave() {
        this._cancelHoverTimer();
        if (this._dateMenu?.hover || this._indicator?.hover)
            return;
        this._activateLedge('hover-leave');
    }

    _cancelHoverTimer() {
        if (this._hoverOpenTimeoutId) {
            GLib.source_remove(this._hoverOpenTimeoutId);
            this._hoverOpenTimeoutId = 0;
        }
    }

    _connectDnd() {
        if (typeof global.backend?.get_dnd !== 'function')
            return;
        this._dnd = global.backend.get_dnd();
        if (!this._dnd)
            return;

        this._dndEnterId = this._dnd.connect('dnd-enter', () => {
            this._cancelHoverTimer();
            this._activateLedge('drag-enter');
        });
        this._dndLeaveId = this._dnd.connect('dnd-leave', () => {
            this._activateLedge('drag-leave');
        });
    }

    _connectWindowManager() {
        this._mapId = global.window_manager.connect('map', (_wm, actor) => {
            const win = actor?.meta_window;
            if (!isLedgeWindow(win))
                return;
            this._placeWindow(win);
            this._followWindow(win);
            actor.translation_y = -20;
            actor.opacity = 0;
            actor.ease({
                translation_y: 0,
                opacity: 255,
                duration: 140,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        });
    }

    _placeWindow(win) {
        try {
            win.make_above();
            win.stick();
        } catch (_e) {
            // Ignore if window state rejects above/sticky.
        }
        const monitor = global.display.get_current_monitor();
        const workArea = win.get_work_area_for_monitor(monitor);
        const frame = win.get_frame_rect();
        const pos = dockedPosition(frame, workArea);
        win.move_frame(false, pos.x, pos.y);
    }

    _followWindow(win) {
        this._unfollowWindow();
        this._shownWindow = win;
        win.connectObject(
            'size-changed', () => {
                const monitor = win.get_monitor();
                const workArea = win.get_work_area_for_monitor(monitor);
                const frame = win.get_frame_rect();
                const pos = dockedPosition(frame, workArea);
                if (pos.x !== frame.x || pos.y !== frame.y)
                    win.move_frame(false, pos.x, pos.y);
            },
            'unmanaged', () => this._unfollowWindow(),
            this
        );
    }

    _unfollowWindow() {
        this._shownWindow?.disconnectObject(this);
        this._shownWindow = null;
    }

    _watchActionGroup() {
        this._actionGroup = Gio.DBusActionGroup.get(
            Gio.DBus.session,
            LEDGE_APP_ID,
            LEDGE_OBJ_PATH
        );
        this._actionStateId = this._actionGroup.connect(
            'action-state-changed',
            (_group, actionName, value) => {
                if (actionName === 'item-count')
                    this._updateBadge(value.deepUnpack());
            }
        );
        const initial = this._actionGroup.get_action_state('item-count');
        if (initial)
            this._updateBadge(initial.deepUnpack());
    }

    _unwatchActionGroup() {
        if (this._actionGroup && this._actionStateId) {
            this._actionGroup.disconnect(this._actionStateId);
            this._actionStateId = 0;
        }
        this._actionGroup = null;
    }

    _updateBadge(count) {
        this._heldCount = Number(count) || 0;
        if (!this._badgeLabel || !this._indicator)
            return;
        if (this._heldCount > 0) {
            this._badgeLabel.text = String(this._heldCount);
            this._indicator.visible = true;
        } else {
            this._indicator.visible = false;
        }
    }

    _watchNotifications() {
        if (!Main.messageTray)
            return;
        Main.messageTray.connectObject(
            'source-added', (_tray, source) => {
                this._trackSource(source);
                this._emitNotificationsChanged();
            },
            'source-removed', (_tray, source) => {
                this._untrackSource(source);
                this._emitNotificationsChanged();
            },
            this
        );
        for (const source of Main.messageTray.getSources())
            this._trackSource(source);
    }

    _unwatchNotifications() {
        Main.messageTray?.disconnectObject(this);
        for (const source of this._trackedSources)
            source.disconnectObject(this);
        this._trackedSources.clear();
        this._notifById.clear();
        this._idByNotif.clear();
    }

    _trackSource(source) {
        if (!source || this._trackedSources.has(source))
            return;
        this._trackedSources.add(source);
        source.connectObject(
            'notification-added', (_src, notif) => {
                this._ensureNotifId(notif);
                this._emitNotificationsChanged();
            },
            'notification-removed', (_src, notif) => {
                const id = this._idByNotif.get(notif);
                if (id) {
                    this._idByNotif.delete(notif);
                    this._notifById.delete(id);
                }
                this._emitNotificationsChanged();
            },
            this
        );
        for (const notif of source.notifications ?? [])
            this._ensureNotifId(notif);
    }

    _untrackSource(source) {
        if (!source)
            return;
        source.disconnectObject(this);
        this._trackedSources.delete(source);
        for (const notif of source.notifications ?? []) {
            const id = this._idByNotif.get(notif);
            if (id) {
                this._idByNotif.delete(notif);
                this._notifById.delete(id);
            }
        }
    }

    _ensureNotifId(notif) {
        let id = this._idByNotif.get(notif);
        if (!id) {
            id = `n${this._nextNotifSeq++}`;
            this._idByNotif.set(notif, id);
            this._notifById.set(id, notif);
        }
        return id;
    }

    _exportBridge() {
        this._dbusBridge = Gio.DBusExportedObject.wrapJSObject(BRIDGE_IFACE_XML, this);
        this._dbusBridge.export(Gio.DBus.session, BRIDGE_DBUS_PATH);
    }

    _unexportBridge() {
        if (this._dbusBridge) {
            this._dbusBridge.unexport();
            this._dbusBridge = null;
        }
    }

    _emitNotificationsChanged() {
        if (!this._dbusBridge)
            return;
        this._dbusBridge.emit_signal('NotificationsChanged', null);
    }

    // D-Bus methods on com.perkelelabs.LedgeBridge
    GetNotifications() {
        const result = [];
        if (!Main.messageTray)
            return result;

        for (const source of Main.messageTray.getSources()) {
            this._trackSource(source);
            const appName = String(source.title ?? '');
            for (const notif of source.notifications ?? []) {
                const id = this._ensureNotifId(notif);
                const iconName = resolveIconName(notif, source);
                const title = String(notif.title ?? '');
                const body = String(notif.body ?? '');
                const ts = notif.datetime ? notif.datetime.to_unix() : Math.floor(Date.now() / 1000);
                result.push([id, appName, iconName, title, body, ts]);
            }
        }
        return result;
    }

    ActivateNotification(id) {
        const notif = this._notifById.get(id);
        if (!notif)
            return;
        try {
            notif.activate();
        } catch (_e) {
            // Ignore already-destroyed notification.
        }
        this._emitNotificationsChanged();
    }

    DismissNotification(id) {
        const notif = this._notifById.get(id);
        if (!notif)
            return;
        try {
            notif.destroy();
        } catch (_e) {
            // Ignore already-destroyed notification.
        }
        this._emitNotificationsChanged();
    }

    ClearNotifications() {
        if (!Main.messageTray)
            return;
        const toDestroy = [];
        for (const source of Main.messageTray.getSources()) {
            for (const notif of source.notifications ?? [])
                toDestroy.push(notif);
        }
        for (const notif of toDestroy) {
            try {
                notif.destroy();
            } catch (_e) {
                // Ignore already-destroyed notification.
            }
        }
        this._emitNotificationsChanged();
    }

    OpenCalendar() {
        if (this._dateMenu?.menu)
            this._dateMenu.menu.open(true);
    }

    _activateLedge(actionName) {
        const params = new GLib.Variant('(sava{sv})', [actionName, [], {}]);
        Gio.DBus.session.call(
            LEDGE_APP_ID,
            LEDGE_OBJ_PATH,
            'org.freedesktop.Application',
            'ActivateAction',
            params,
            null,
            Gio.DBusCallFlags.NO_AUTO_START,
            500,
            null,
            (_conn, res) => {
                try {
                    Gio.DBus.session.call_finish(res);
                } catch (_e) {
                    if (actionName === 'toggle' || actionName === 'show' || actionName === 'hover-enter') {
                        try {
                            GLib.spawn_command_line_async(
                                `${GLib.get_home_dir()}/.local/bin/ledge ${actionName}`
                            );
                        } catch (_err) {
                            // Ignore spawn failure.
                        }
                    }
                }
            }
        );
    }

    _patchAppSwitcher() {
        const ext = this;
        const appSystem = Shell.AppSystem.get_default();

        this._origPopupInit = AltTab.AppSwitcherPopup.prototype._init;
        AltTab.AppSwitcherPopup.prototype._init = function () {
            // Temporarily hide Ledge from Shell.AppSystem.get_running() while constructing Cmd+Tab.
            const origGetRunning = Shell.AppSystem.prototype.get_running;
            Shell.AppSystem.prototype.get_running = function () {
                return origGetRunning.call(this).filter(app => {
                    const id = (app?.get_id?.() ?? '').toLowerCase();
                    return !id.includes('ledge');
                });
            };
            try {
                ext._origPopupInit.call(this);
            } finally {
                Shell.AppSystem.prototype.get_running = origGetRunning;
            }

            // Ensure GNOME Files is always present in Cmd+Tab, even with 0 open windows.
            const hasFiles = this._items?.some(icon => icon.app?.get_id?.() === NAUTILUS_ID);
            if (!hasFiles && this._switcherList) {
                const nautilusApp = appSystem.lookup_app(NAUTILUS_ID);
                if (nautilusApp) {
                    const appIcon = new AltTab.AppIcon(nautilusApp);
                    appIcon.cachedWindows = [];
                    this._switcherList._addIcon(appIcon);
                }
            }
        };

        this._origPopupFinish = AltTab.AppSwitcherPopup.prototype._finish;
        AltTab.AppSwitcherPopup.prototype._finish = function (timestamp) {
            const appIcon = this._items?.[this._selectedIndex];
            if (appIcon && (!appIcon.cachedWindows || appIcon.cachedWindows.length === 0)) {
                appIcon.app.open_new_window(-1);
                SwitcherPopup.SwitcherPopup.prototype._finish.call(this, timestamp);
                return;
            }
            ext._origPopupFinish.call(this, timestamp);
        };

        this._origSelect = AltTab.AppSwitcherPopup.prototype._select;
        AltTab.AppSwitcherPopup.prototype._select = function (app, window, forceAppFocus) {
            const item = this._items?.[app];
            const safeWindow =
                window != null && (!item?.cachedWindows || item.cachedWindows.length === 0)
                    ? null
                    : window;
            ext._origSelect.call(this, app, safeWindow, forceAppFocus);
        };

        this._origCreateThumbnails = AltTab.AppSwitcherPopup.prototype._createThumbnails;
        AltTab.AppSwitcherPopup.prototype._createThumbnails = function () {
            const appIcon = this._items?.[this._selectedIndex];
            if (!appIcon || !appIcon.cachedWindows || appIcon.cachedWindows.length === 0)
                return;
            ext._origCreateThumbnails.call(this);
        };
    }

    _unpatchAppSwitcher() {
        if (this._origPopupInit) {
            AltTab.AppSwitcherPopup.prototype._init = this._origPopupInit;
            this._origPopupInit = null;
        }
        if (this._origPopupFinish) {
            AltTab.AppSwitcherPopup.prototype._finish = this._origPopupFinish;
            this._origPopupFinish = null;
        }
        if (this._origSelect) {
            AltTab.AppSwitcherPopup.prototype._select = this._origSelect;
            this._origSelect = null;
        }
        if (this._origCreateThumbnails) {
            AltTab.AppSwitcherPopup.prototype._createThumbnails = this._origCreateThumbnails;
            this._origCreateThumbnails = null;
        }
    }
}
