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
const HOVER_OPEN_DELAY_MS = 300;
const DRAG_OPEN_DELAY_MS = 90;
const DRAG_LEAVE_GRACE_MS = 140;
const DRAG_ENGAGED_POLL_MS = 100;
const INTERNAL_DRAG_POLL_MS = 60;
const DRAG_ENGAGED_MARGIN_PX = 28;
const INTERNAL_DRAG_EXIT_MARGIN_PX = 18;
const NON_PANEL_EDGE_HEIGHT_PX = 8;
const FALLBACK_SHELF_WIDTH = 672;
const FALLBACK_SHELF_HEIGHT = 300;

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

export function isPointInRect(x, y, rect) {
    if (!rect || rect.width <= 0 || rect.height <= 0)
        return false;
    return x >= rect.x && x < rect.x + rect.width &&
        y >= rect.y && y < rect.y + rect.height;
}

export function unionRects(a, b) {
    if (!a)
        return b ?? null;
    if (!b)
        return a;
    const x1 = Math.min(a.x, b.x);
    const y1 = Math.min(a.y, b.y);
    const x2 = Math.max(a.x + a.width, b.x + b.width);
    const y2 = Math.max(a.y + a.height, b.y + b.height);
    return {x: x1, y: y1, width: x2 - x1, height: y2 - y1};
}

export function computeDragTriggerRect(monitor, panelRect, clockRect, isPrimaryPanelVisible) {
    if (!monitor || monitor.inFullscreen)
        return null;

    const minWidth = Math.min(420, Math.round(monitor.width * 0.4));
    const maxWidth = Math.round(monitor.width * 0.56);

    let centerX = monitor.x + Math.round(monitor.width / 2);
    let baseWidth = minWidth;

    if (isPrimaryPanelVisible && clockRect && clockRect.width > 0) {
        centerX = Math.round(clockRect.x + clockRect.width / 2);
        baseWidth = Math.max(minWidth, Math.round(clockRect.width + 220));
    }

    const width = Math.min(baseWidth, maxWidth);
    const minLeft = monitor.x + Math.round(monitor.width * 0.22);
    const maxRight = monitor.x + Math.round(monitor.width * 0.78);

    let x1 = Math.max(minLeft, Math.round(centerX - width / 2));
    let x2 = Math.min(maxRight, x1 + width);
    if (x2 - x1 < width)
        x1 = Math.max(minLeft, x2 - width);

    let y1 = monitor.y;
    let y2;
    if (isPrimaryPanelVisible && panelRect && panelRect.height > 0) {
        y1 = panelRect.y;
        y2 = panelRect.y + panelRect.height;
    } else {
        // Non-panel monitor: require hitting the very top screen edge so dragging tabs/toolbars does not trigger.
        y2 = monitor.y + NON_PANEL_EDGE_HEIGHT_PX;
    }

    return {
        x: x1,
        y: y1,
        width: Math.max(0, x2 - x1),
        height: Math.max(0, y2 - y1),
    };
}

export function computeEngagedRect(monitor, workArea, shelfRect, marginPx) {
    let base = shelfRect;
    if (!base && workArea) {
        const w = Math.min(FALLBACK_SHELF_WIDTH, workArea.width);
        const h = Math.min(FALLBACK_SHELF_HEIGHT, workArea.height);
        base = {
            x: workArea.x + Math.round((workArea.width - w) / 2),
            y: workArea.y,
            width: w,
            height: h,
        };
    }
    if (!base)
        return null;

    const top = monitor ? Math.min(monitor.y, base.y) : base.y - marginPx;
    const bottom = base.y + base.height + marginPx;
    return {
        x: base.x - marginPx,
        y: top,
        width: base.width + marginPx * 2,
        height: Math.max(0, bottom - top),
    };
}

function getActorRect(actor) {
    if (!actor || !actor.visible)
        return null;
    const [x, y] = actor.get_transformed_position();
    const [width, height] = actor.get_transformed_size();
    if (!Number.isFinite(x) || !Number.isFinite(y) || width <= 0 || height <= 0)
        return null;
    return {x, y, width, height};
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
        this._isPinned = false;
        this._internalDragFromApp = false;
        this._hoverOpenTimeoutId = 0;
        this._dndActive = false;
        this._dndEngaged = false;
        this._dndIsInternal = false;
        this._dndInternalTucked = false;
        this._dndTuckedWindow = null;
        this._dndEngagedMonitorIndex = -1;
        this._dndOpenTimeoutId = 0;
        this._dndLeaveTimeoutId = 0;
        this._dndPollTimeoutId = 0;
        this._internalRestoreTimeoutId = 0;
        this._dndHoverHighlighted = false;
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
        this._cancelDndTimers();
        this._cancelInternalRestoreTimer();
        this._setDndHoverHighlight(false);
        if (this._dndTuckedWindow && !this._dndTuckedWindow.is_hidden()) {
            const actor = this._dndTuckedWindow.get_compositor_private?.();
            if (actor) {
                actor.translation_y = 0;
                actor.opacity = 255;
            }
        }
        this._dndActive = false;
        this._dndEngaged = false;
        this._dndIsInternal = false;
        this._dndInternalTucked = false;
        this._dndTuckedWindow = null;
        this._dndEngagedMonitorIndex = -1;
        this._isPinned = false;
        this._internalDragFromApp = false;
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
        if (this._dnd && this._dndPositionId) {
            this._dnd.disconnect(this._dndPositionId);
            this._dndPositionId = 0;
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
        this._setDndHoverHighlight(false);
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
        if (this._dndActive || Main.overview.visible || this._dateMenu?.menu?.isOpen)
            return;
        this._cancelHoverTimer();
        this._hoverOpenTimeoutId = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT,
            HOVER_OPEN_DELAY_MS,
            () => {
                this._hoverOpenTimeoutId = 0;
                const stillHovering = Boolean(this._dateMenu?.hover || this._indicator?.hover);
                if (
                    stillHovering &&
                    !this._dndActive &&
                    !Main.overview.visible &&
                    !this._dateMenu?.menu?.isOpen
                )
                    this._activateLedge('hover-enter');
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    _onClockHoverLeave() {
        if (this._dndActive)
            return;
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
            this._cancelDndTimers();
            this._cancelInternalRestoreTimer();
            this._setDndHoverHighlight(false);
            this._dndActive = true;
            this._dndEngaged = false;
            this._dndInternalTucked = false;
            this._dndTuckedWindow = null;
            this._dndEngagedMonitorIndex = -1;

            const [x, y] = global.get_pointer();
            this._dndIsInternal =
                this._internalDragFromApp || this._isPointInLedgeWindow(x, y, 0);
            if (this._dndIsInternal) {
                this._handleInternalDragPosition(x, y);
                if (!this._dndInternalTucked)
                    this._scheduleDndPoll();
            } else {
                this._handleDndPosition(x, y);
            }
        });

        this._dndPositionId = this._dnd.connect('dnd-position-change', (_dnd, x, y) => {
            if (!this._dndActive)
                return;
            if (this._dndIsInternal) {
                this._handleInternalDragPosition(x, y);
                return;
            }
            this._handleDndPosition(x, y);
        });

        this._dndLeaveId = this._dnd.connect('dnd-leave', () => {
            this._cancelDndTimers();
            this._setDndHoverHighlight(false);
            const wasEngaged = this._dndEngaged;
            const tuckedWin = this._dndInternalTucked ? this._dndTuckedWindow : null;
            this._dndActive = false;
            this._dndEngaged = false;
            this._dndIsInternal = false;
            this._dndInternalTucked = false;
            this._dndTuckedWindow = null;
            this._dndEngagedMonitorIndex = -1;
            if (wasEngaged)
                this._activateLedge('drag-leave');
            if (tuckedWin)
                this._scheduleInternalRestoreCheck(tuckedWin);
        });
    }

    _handleInternalDragPosition(x, y) {
        if (this._dndInternalTucked || this._isPinned || !this._isLedgeVisible())
            return;
        if (!this._isPointInLedgeWindow(x, y, INTERNAL_DRAG_EXIT_MARGIN_PX))
            this._tuckWindowForInternalDrag();
    }

    _tuckWindowForInternalDrag() {
        if (this._dndInternalTucked || this._isPinned || !this._isLedgeVisible())
            return;
        this._dndInternalTucked = true;
        this._dndTuckedWindow = this._shownWindow;
        this._cancelDndPollTimer();
        const actor = this._shownWindow?.get_compositor_private?.();
        if (actor) {
            actor.ease({
                translation_y: -20,
                opacity: 0,
                duration: 110,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        }
        this._activateLedge('internal-drag-out');
    }

    _scheduleInternalRestoreCheck(tuckedWin) {
        this._cancelInternalRestoreTimer();
        this._internalRestoreTimeoutId = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT,
            200,
            () => {
                this._internalRestoreTimeoutId = 0;
                if (this._shownWindow === tuckedWin && this._isLedgeVisible()) {
                    const actor = tuckedWin.get_compositor_private?.();
                    if (actor) {
                        actor.ease({
                            translation_y: 0,
                            opacity: 255,
                            duration: 120,
                            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
                        });
                    }
                }
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    _cancelInternalRestoreTimer() {
        if (this._internalRestoreTimeoutId) {
            GLib.source_remove(this._internalRestoreTimeoutId);
            this._internalRestoreTimeoutId = 0;
        }
    }

    _handleDndPosition(x, y) {
        if (Main.overview.visible || this._dateMenu?.menu?.isOpen) {
            this._setDndHoverHighlight(false);
            this._cancelDndOpenTimer();
            if (this._dndEngaged)
                this._disengageDnd();
            return;
        }

        const trigger = this._checkDragTrigger(x, y);
        this._setDndHoverHighlight(trigger.hit && trigger.onPrimaryPanel);

        if (!this._dndEngaged) {
            // If Ledge is already open (e.g. held items or clock hover), engage as soon as
            // the user drags directly onto Ledge so hover auto-hide does not dismiss it.
            if (this._isLedgeVisible() && this._isPointInLedgeWindow(x, y, 0)) {
                this._engageDnd(this._getMonitorAt(x, y));
                return;
            }

            if (trigger.hit) {
                if (!this._dndOpenTimeoutId) {
                    this._dndOpenTimeoutId = GLib.timeout_add(
                        GLib.PRIORITY_DEFAULT,
                        DRAG_OPEN_DELAY_MS,
                        () => {
                            this._dndOpenTimeoutId = 0;
                            if (
                                !this._dndActive ||
                                this._dndIsInternal ||
                                this._dndEngaged ||
                                Main.overview.visible ||
                                this._dateMenu?.menu?.isOpen
                            )
                                return GLib.SOURCE_REMOVE;
                            const [px, py] = global.get_pointer();
                            const stillInTrigger = this._checkDragTrigger(px, py);
                            if (stillInTrigger.hit)
                                this._engageDnd(this._getMonitorAt(px, py));
                            else
                                this._setDndHoverHighlight(false);
                            return GLib.SOURCE_REMOVE;
                        }
                    );
                }
            } else {
                this._cancelDndOpenTimer();
            }
            return;
        }

        // Already engaged: keep open while cursor stays in the engaged monitor's trigger bar
        // or padded Ledge area.
        const engagedMonitorIdx = this._isLedgeVisible()
            ? this._shownWindow.get_monitor()
            : this._dndEngagedMonitorIndex;
        const sameMonitorTrigger = trigger.hit &&
            (engagedMonitorIdx < 0 || trigger.monitorIndex === engagedMonitorIdx);
        const inEngagedArea = sameMonitorTrigger || this._isPointInEngagedArea(x, y);
        if (inEngagedArea) {
            this._cancelDndLeaveTimer();
        } else if (!this._dndLeaveTimeoutId) {
            this._dndLeaveTimeoutId = GLib.timeout_add(
                GLib.PRIORITY_DEFAULT,
                DRAG_LEAVE_GRACE_MS,
                () => {
                    this._dndLeaveTimeoutId = 0;
                    if (!this._dndActive || !this._dndEngaged)
                        return GLib.SOURCE_REMOVE;
                    const [px, py] = global.get_pointer();
                    const stillTrigger = this._checkDragTrigger(px, py);
                    const curMonIdx = this._isLedgeVisible()
                        ? this._shownWindow.get_monitor()
                        : this._dndEngagedMonitorIndex;
                    const stillSameTrigger = stillTrigger.hit &&
                        (curMonIdx < 0 || stillTrigger.monitorIndex === curMonIdx);
                    if (!stillSameTrigger && !this._isPointInEngagedArea(px, py))
                        this._disengageDnd();
                    return GLib.SOURCE_REMOVE;
                }
            );
        }
    }

    _engageDnd(monitor) {
        this._cancelDndOpenTimer();
        this._cancelDndLeaveTimer();
        this._dndEngaged = true;
        this._dndEngagedMonitorIndex = monitor ? monitor.index : -1;
        this._activateLedge('drag-enter');

        // Lightweight safety poll only while Ledge is drag-engaged so dragging far away
        // still tucks Ledge back up even if pointer motion events stop over a surface.
        this._scheduleDndPoll();
    }

    _scheduleDndPoll() {
        this._cancelDndPollTimer();
        const pollForInternal = this._dndActive && this._dndIsInternal && !this._dndInternalTucked;
        const pollForExternal = this._dndActive && !this._dndIsInternal && this._dndEngaged;
        if (!pollForInternal && !pollForExternal)
            return;
        const intervalMs = pollForInternal ? INTERNAL_DRAG_POLL_MS : DRAG_ENGAGED_POLL_MS;
        this._dndPollTimeoutId = GLib.timeout_add(
            GLib.PRIORITY_DEFAULT,
            intervalMs,
            () => {
                this._dndPollTimeoutId = 0;
                if (!this._dndActive)
                    return GLib.SOURCE_REMOVE;
                const [px, py] = global.get_pointer();
                if (this._dndIsInternal) {
                    if (this._dndInternalTucked)
                        return GLib.SOURCE_REMOVE;
                    this._handleInternalDragPosition(px, py);
                    if (this._dndActive && this._dndIsInternal && !this._dndInternalTucked && !this._dndPollTimeoutId)
                        this._scheduleDndPoll();
                } else if (this._dndEngaged) {
                    this._handleDndPosition(px, py);
                    if (this._dndActive && !this._dndIsInternal && this._dndEngaged && !this._dndPollTimeoutId)
                        this._scheduleDndPoll();
                }
                return GLib.SOURCE_REMOVE;
            }
        );
    }

    _disengageDnd() {
        this._cancelDndLeaveTimer();
        this._cancelDndPollTimer();
        this._setDndHoverHighlight(false);
        if (this._dndEngaged) {
            this._dndEngaged = false;
            this._dndEngagedMonitorIndex = -1;
            this._activateLedge('drag-leave');
        }
    }

    _cancelDndOpenTimer() {
        if (this._dndOpenTimeoutId) {
            GLib.source_remove(this._dndOpenTimeoutId);
            this._dndOpenTimeoutId = 0;
        }
    }

    _cancelDndLeaveTimer() {
        if (this._dndLeaveTimeoutId) {
            GLib.source_remove(this._dndLeaveTimeoutId);
            this._dndLeaveTimeoutId = 0;
        }
    }

    _cancelDndPollTimer() {
        if (this._dndPollTimeoutId) {
            GLib.source_remove(this._dndPollTimeoutId);
            this._dndPollTimeoutId = 0;
        }
    }

    _cancelDndTimers() {
        this._cancelDndOpenTimer();
        this._cancelDndLeaveTimer();
        this._cancelDndPollTimer();
    }

    _setDndHoverHighlight(active) {
        const next = Boolean(active);
        if (this._dndHoverHighlighted === next)
            return;
        this._dndHoverHighlighted = next;
        if (!this._dateMenu)
            return;
        if (next)
            this._dateMenu.add_style_class_name('ledge-dnd-hover');
        else
            this._dateMenu.remove_style_class_name('ledge-dnd-hover');
    }

    _getMonitorAt(x, y) {
        const monitors = Main.layoutManager?.monitors ?? [];
        for (const mon of monitors) {
            if (x >= mon.x && x < mon.x + mon.width && y >= mon.y && y < mon.y + mon.height)
                return mon;
        }
        return Main.layoutManager?.currentMonitor ?? Main.layoutManager?.primaryMonitor ?? null;
    }

    _getClockRect() {
        return unionRects(getActorRect(this._dateMenu), getActorRect(this._indicator));
    }

    _checkDragTrigger(x, y) {
        const monitor = this._getMonitorAt(x, y);
        if (!monitor || monitor.inFullscreen)
            return {hit: false, onPrimaryPanel: false, monitorIndex: -1};

        const primary = Main.layoutManager?.primaryMonitor ?? null;
        const isPrimary = primary !== null && monitor.index === primary.index;
        const panelRect = isPrimary ? getActorRect(Main.panel) : null;
        const isPrimaryPanelVisible = isPrimary && panelRect !== null && panelRect.height > 0;

        if (isPrimary && !isPrimaryPanelVisible)
            return {hit: false, onPrimaryPanel: false, monitorIndex: monitor.index};

        // Fast vertical exit for normal drags inside application windows.
        const maxTriggerY = isPrimaryPanelVisible
            ? panelRect.y + panelRect.height
            : monitor.y + NON_PANEL_EDGE_HEIGHT_PX;
        if (y < monitor.y || y >= maxTriggerY)
            return {hit: false, onPrimaryPanel: false, monitorIndex: monitor.index};

        const clockRect = isPrimaryPanelVisible ? this._getClockRect() : null;
        const triggerRect = computeDragTriggerRect(
            monitor,
            panelRect,
            clockRect,
            isPrimaryPanelVisible
        );
        return {
            hit: isPointInRect(x, y, triggerRect),
            onPrimaryPanel: isPrimaryPanelVisible,
            monitorIndex: monitor.index,
        };
    }

    _isLedgeVisible() {
        return Boolean(this._shownWindow && !this._shownWindow.is_hidden());
    }

    _isPointInLedgeWindow(x, y, marginPx) {
        if (!this._isLedgeVisible())
            return false;
        const frame = this._shownWindow.get_frame_rect();
        if (!frame || frame.width <= 0 || frame.height <= 0)
            return false;
        return isPointInRect(x, y, {
            x: frame.x - marginPx,
            y: frame.y - marginPx,
            width: frame.width + marginPx * 2,
            height: frame.height + marginPx * 2,
        });
    }

    _isPointInEngagedArea(x, y) {
        const monitors = Main.layoutManager?.monitors ?? [];
        if (this._isLedgeVisible()) {
            const winMonIdx = this._shownWindow.get_monitor();
            const mon = monitors[winMonIdx] ?? this._getMonitorAt(x, y);
            const frame = this._shownWindow.get_frame_rect();
            const engagedRect = computeEngagedRect(mon, null, frame, DRAG_ENGAGED_MARGIN_PX);
            return isPointInRect(x, y, engagedRect);
        }
        const mon =
            (this._dndEngagedMonitorIndex >= 0 ? monitors[this._dndEngagedMonitorIndex] : null) ??
            this._getMonitorAt(x, y);
        if (!mon)
            return false;
        const workArea = Main.layoutManager.getWorkAreaForMonitor(mon.index);
        const engagedRect = computeEngagedRect(mon, workArea, null, DRAG_ENGAGED_MARGIN_PX);
        return isPointInRect(x, y, engagedRect);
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
                if (actionName === 'item-count') {
                    this._updateBadge(value.deepUnpack());
                } else if (actionName === 'pinned') {
                    this._isPinned = Boolean(value.deepUnpack());
                } else if (actionName === 'internal-drag') {
                    this._onInternalDragStateChanged(Boolean(value.deepUnpack()));
                }
            }
        );
        const initialCount = this._actionGroup.get_action_state('item-count');
        if (initialCount)
            this._updateBadge(initialCount.deepUnpack());
        const initialPinned = this._actionGroup.get_action_state('pinned');
        if (initialPinned)
            this._isPinned = Boolean(initialPinned.deepUnpack());
        const initialInternal = this._actionGroup.get_action_state('internal-drag');
        if (initialInternal)
            this._internalDragFromApp = Boolean(initialInternal.deepUnpack());
    }

    _onInternalDragStateChanged(active) {
        this._internalDragFromApp = active;
        if (active && this._dndActive && !this._dndIsInternal) {
            this._cancelDndTimers();
            this._setDndHoverHighlight(false);
            this._dndEngaged = false;
            this._dndEngagedMonitorIndex = -1;
            this._dndIsInternal = true;
            this._dndInternalTucked = false;
            this._dndTuckedWindow = null;
            const [x, y] = global.get_pointer();
            this._handleInternalDragPosition(x, y);
            if (!this._dndInternalTucked)
                this._scheduleDndPoll();
        }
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
