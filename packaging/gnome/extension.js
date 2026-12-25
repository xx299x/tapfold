import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import Meta from 'gi://Meta';
import Clutter from 'gi://Clutter';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// This API never accepts executable code, launch commands or file paths.
// Titles are returned only to the explicit window picker.
const xml = `<node><interface name="io.tapfold.Windows">
  <method name="Ping"><arg type="s" direction="out"/></method>
  <method name="Fullscreen"><arg type="s" direction="out"/></method>
  <method name="Windows"><arg type="b" direction="in"/><arg type="s" direction="out"/></method>
  <method name="Focus"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
  <method name="Request">
    <arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="s" direction="out"/>
  </method>
  <method name="Action"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
</interface></node>`;

const normalize = s => (s ?? '').trim().toLowerCase().replace(/\.desktop$/, '');

function activate(win) {
    if (win.minimized)
        win.unminimize();
    Main.activateWindow(win, global.get_current_time());
    return 'focused';
}

export default class Tapfold extends Extension {
    enable() {
        this.pending = new Map();
        this.session = GLib.uuid_string_random();
        this.bus = Gio.DBusExportedObject.wrapJSObject(xml, this);
        this.bus.export(Gio.DBus.session, '/io/tapfold/Windows');
    }

    disable() {
        this.bus?.unexport();
        this.bus = null;
        this.pending.clear();
    }

    Ping() {
        return 'tapfold-5';
    }

    Fullscreen() {
        if (Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return 'locked';
        const w = global.display.get_focus_window();
        if (Main.overview?.visible || !w || w.minimized || w.is_override_redirect() ||
            !(w.is_fullscreen?.() ?? w.fullscreen))
            return '[]';
        const app = Shell.WindowTracker.get_default().get_window_app(w);
        // No window titles, command lines or application paths.
        return JSON.stringify([w.get_wm_class() ?? '', w.get_wm_class_instance() ?? '',
            w.get_gtk_application_id() ?? '', app?.get_id() ?? '']);
    }

    _id(w) {
        return this.session + ':' + w.get_stable_sequence();
    }

    Windows(focused) {
        if (Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return 'locked';
        const sys = Shell.AppSystem.get_default();
        const tracker = Shell.WindowTracker.get_default();
        const wins = focused ? [global.display.get_focus_window()] :
            global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
        const list = [];
        for (const w of wins) {
            if (!w || w.skip_taskbar || w.is_override_redirect())
                continue;
            const app = tracker.get_window_app(w);
            const desktop = app?.get_id();
            if (!desktop?.endsWith('.desktop') || !sys.lookup_app(desktop))
                continue;
            list.push({id: this._id(w), desktop,
                title: focused ? '' : (w.get_title() ?? '').slice(0, 512)});
        }
        return JSON.stringify(list);
    }

    Focus(desktop, preferred) {
        return this._request(desktop, '', '', 'focus', preferred);
    }

    Request(desktop, wmClass, title, mode) {
        return this._request(desktop, wmClass, title, mode, '');
    }

    _request(desktop, wmClass, title, mode, preferred) {
        if (Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return 'locked';
        const ids = [desktop, wmClass].map(normalize).filter(Boolean);
        if (!ids.length || !['focus', 'cycle', 'toggle'].includes(mode))
            return 'invalid';
        const sys = Shell.AppSystem.get_default();
        const app = desktop ? sys.lookup_app(desktop) : null;
        const tracker = Shell.WindowTracker.get_default();
        // The alt-tab list alone can omit minimized windows, windows on
        // another workspace, and clients still setting their WM_CLASS.
        const owned = new Set(app?.get_windows() ?? []);
        const candidates = new Set([
            ...global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null),
            ...owned,
            ...global.get_window_actors().map(actor => actor.meta_window),
        ]);
        const wins = [];
        let found = false;
        for (const w of candidates) {
            if (!w || w.is_override_redirect())
                continue;
            const names = [tracker.get_window_app(w)?.get_id(), w.get_gtk_application_id(),
                w.get_wm_class(), w.get_wm_class_instance()];
            if (!owned.has(w) && (preferred ? names[0] !== desktop :
                !names.some(n => ids.includes(normalize(n)))))
                continue;
            found = true;
            if (w.skip_taskbar || (title && !(w.get_title() ?? '').includes(title)))
                continue;
            wins.push(w);
        }

        // Each keypress is handled by a different CLI process. Reserve the
        // launch here, synchronously, before replying to the first one.
        const now = GLib.get_monotonic_time();
        for (const [id, since] of this.pending) {
            if (now - since >= 30 * GLib.USEC_PER_SEC)
                this.pending.delete(id);
        }
        const pending = ids.some(id => this.pending.has(id));
        if (!wins.length) {
            if (pending || app?.get_state() === Shell.AppState.STARTING)
                return 'pending';
            if (found || app?.get_state() === Shell.AppState.RUNNING)
                return 'unmatched';
            for (const id of ids)
                this.pending.set(id, now);
            return 'launch';
        }

        const recent = ids.some(id => this.pending.has(id) &&
            now - this.pending.get(id) < GLib.USEC_PER_SEC);
        if (!recent) {
            for (const id of ids)
                this.pending.delete(id);
        }
        const focused = global.display.get_focus_window();
        const current = focused?.minimized ? null : focused;
        const exact = preferred && wins.find(w => this._id(w) === preferred);
        if (exact)
            return current === exact ? 'focused' : activate(exact);
        if (wins.includes(current)) {
            if (recent)
                return 'focused';
            if (mode === 'toggle' && current.can_minimize()) {
                current.minimize();
                return 'minimized';
            }
            if (mode === 'cycle' && wins.length > 1) {
                // get_tab_list starts with the most recently used window.
                // Raising the oldest match rotates all windows, even after Alt+Tab.
                return activate(wins.findLast(w => w !== current));
            }
            return 'focused';
        }
        return activate(wins[0]);
    }

    Action(name) {
        if (Main.sessionMode.isLocked || Main.sessionMode.isGreeter)
            return 'locked';
        if (name === 'notify-open' || name === 'notify-dismiss') {
            const banner = Main.messageTray._banner;
            const n = banner?.notification ?? banner?._notification ??
                Main.messageTray.getSources().flatMap(s => s.notifications ?? []).at(-1);
            if (name === 'notify-open') n?.activate();
            else n?.destroy();
            return 'ok';
        }
        const w = global.display.get_focus_window();
        if (!w || w.skip_taskbar)
            return 'missing';
        const r = w.get_frame_rect();
        const moves = {left: [-200, 0], right: [200, 0], up: [0, -200], down: [0, 200]};
        if (Object.hasOwn(moves, name)) {
            const [dx, dy] = moves[name];
            w.move_frame(true, r.x + dx, r.y + dy);
        } else if (name === 'next-monitor') {
            const count = global.display.get_n_monitors();
            if (count > 1) w.move_to_monitor((w.get_monitor() + 1) % count);
        } else if (name === 'fit') {
            if (w.is_fullscreen()) w.unmake_fullscreen();
            if (w.get_maximized?.()) w.unmaximize(w.get_maximized());
            else if (w.is_maximized?.()) w.unmaximize();
            const a = w.get_work_area_current_monitor();
            const width = Math.round(a.width * Math.sqrt(0.75));
            const height = Math.round(a.height * Math.sqrt(0.75));
            w.move_resize_frame(true, a.x + Math.round((a.width - width) / 2),
                a.y + Math.round((a.height - height) / 2), width, height);
        } else if (name === 'above') {
            if (w.is_above()) w.unmake_above();
            else w.make_above();
        } else if (/^grid-[0-5]$/.test(name)) {
            const i = Number(name.at(-1));
            const seat = global.stage.context?.get_backend()?.get_default_seat() ??
                Clutter.get_default_backend().get_default_seat();
            seat.warp_pointer(Math.round(r.x + r.width * ((i % 3 + 0.5) / 3)),
                Math.round(r.y + r.height * ((Math.floor(i / 3) + 0.5) / 2)));
        } else {
            return 'unknown';
        }
        return 'ok';
    }
}
