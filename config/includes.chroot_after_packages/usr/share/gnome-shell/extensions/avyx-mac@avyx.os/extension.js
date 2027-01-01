// AVYX Mac behaviour for GNOME Shell 48. It gives GNOME the top bar, the widgets and the behaviour of the AVYX Desktop:
//   1. GNOME opens the Overview after sign-in; here the desktop is shown instead.
//   2. Top bar, left: the AVYX wordmark (the shell theme), then the name of the active app (bold) with its menu, and the
//      File, Edit, View, Go, Window and Help menus like the AVYX Desktop (Edit, View and Window only while a window is open).
//      Every item does something real: it acts on the active app or window (Edit and zoom send the usual keys to it).
//   3. The clock sits on the right, after the status icons.
//   4. Desktop widgets: an analogue clock and a month calendar on the right of the desktop.
//   5. A "Search or Ask" pill under the top bar (it hides itself when a window is under it): it opens the search of the Overview;
//      its microphone button mutes and unmutes the microphone.
//   6. In the test virtual machine of the AVYX build only (the file /run/avyx-ci exists there): a self test that clicks every button
//      of the top bar with a virtual mouse and reports which menus opened (see _probeRun). It does nothing on a real computer.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const CITY = {Calcutta: 'Kolkata', Saigon: 'Ho Chi Minh', Katmandu: 'Kathmandu', Rangoon: 'Yangon', UTC: 'UTC'};
const MONTHS = ['JANUARY', 'FEBRUARY', 'MARCH', 'APRIL', 'MAY', 'JUNE', 'JULY', 'AUGUST', 'SEPTEMBER', 'OCTOBER', 'NOVEMBER', 'DECEMBER'];
// The colours of the widgets in Light and in Dark. Which one is used follows the colour scheme of GNOME (`avyx-appearance` sets it,
// from Settings > Wallpaper & Appearance or by the clock in Automatic).
const LOOK = {
    light: {
        card: 'background-color: rgba(250,250,252,0.86); border: 1px solid rgba(255,255,255,0.75); border-radius: 22px; ' +
              'box-shadow: 0 8px 30px rgba(0,0,0,0.30);',
        city: 'rgba(0,0,0,0.55)', weekday: 'rgba(0,0,0,0.45)', weekend: 'rgba(0,0,0,0.36)', day: 'rgba(0,0,0,0.82)',
        face: [1, 1, 1, 0.92], rim: [0.1, 0.1, 0.12, 0.18], ink: [0.1, 0.1, 0.12],
    },
    dark: {
        card: 'background-color: rgba(38,38,42,0.80); border: 1px solid rgba(255,255,255,0.16); border-radius: 22px; ' +
              'box-shadow: 0 8px 30px rgba(0,0,0,0.50);',
        city: 'rgba(255,255,255,0.62)', weekday: 'rgba(255,255,255,0.50)', weekend: 'rgba(255,255,255,0.38)', day: 'rgba(255,255,255,0.90)',
        face: [0.11, 0.11, 0.13, 0.92], rim: [1, 1, 1, 0.20], ink: [0.96, 0.96, 0.98],
    },
};
const COLUMN = 330;   // width of both widget cards, like the widget column of the AVYX Desktop

function tryDo(what, f) {
    try {
        f();
    } catch (e) {
        console.error(`avyx-mac: ${what}: ${e}`);
    }
}

// ---- the self test of the build machine (talks to the AVYX test agent through files in the private runtime folder of the user)
const PROBE_DIR = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'avyx-probe']);
const sleepMs = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));

function appendLine(path, line) {
    const out = Gio.File.new_for_path(path).append_to(Gio.FileCreateFlags.NONE, null);
    out.write_all(new TextEncoder().encode(`${line}\n`), null);
    out.close(null);
}

function writeText(path, text) {
    Gio.File.new_for_path(path).replace_contents(new TextEncoder().encode(text), null, false, Gio.FileCreateFlags.REPLACE_DESTINATION, null);
}

// the name shown for an app: the AVYX apps are listed under their plain names, not under their window class
const NAMES = {
    'org.avyx.files': 'Files', 'avyx-files': 'Files', 'org.avyx.store': 'Store', 'avyx-store': 'Store',
    'org.avyx.settings': 'Settings', 'avyx-settings': 'Settings', 'org.avyx.installer': 'Installer', 'avyx-installer': 'Installer',
    'brave-browser': 'Brave', 'org.gnome.Nautilus': 'Files', 'org.gnome.Console': 'Terminal',
};
function appTitle(app) {
    const id = String(app.get_id?.() ?? '').replace(/\.desktop$/, '');
    const name = String(app.get_name() ?? '');
    return NAMES[id] ?? NAMES[name] ?? NAMES[name.toLowerCase()] ?? (name.startsWith('org.avyx.') ? name.slice(9) : name);
}

export default class AvyxMac extends Extension {
    enable() {
        this._ids = [];        // [object, signal id]
        this._sources = [];    // GLib source ids
        this._actors = [];     // actors added to the shell
        this._hadOverview = null;
        tryDo('scheme', () => {
            this._iface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        });
        this._dark = this._isDark();

        tryDo('overview', () => this._noOverview());
        tryDo('menus', () => this._menus());
        tryDo('clock', () => this._moveClock());
        tryDo('widgets', () => this._widgets());
        tryDo('pill', () => this._pill());
        tryDo('log', () => this._logOpens());
        tryDo('ready', () => this._readyMark());
        this._timer(1, () => this._probeCheck());
    }

    // ------------------------------------------------------------------------------------------ helpers
    _connect(obj, sig, f) {
        this._ids.push([obj, obj.connect(sig, f)]);
    }

    _timer(seconds, f) {
        this._sources.push(GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, seconds, () => {
            tryDo('timer', f);
            return GLib.SOURCE_CONTINUE;
        }));
    }

    _isDark() {
        try {
            return this._iface?.get_string('color-scheme') === 'prefer-dark';
        } catch (_e) {
            return false;
        }
    }

    _look() {
        return LOOK[this._dark ? 'dark' : 'light'];
    }

    // The colour scheme changed (Light, Dark): the widgets are drawn again in the other colours.
    _restyle() {
        this._dark = this._isDark();
        const k = this._look();
        this._clockCard?.set_style(`${k.card} padding: 12px 16px 14px 16px;`);
        this._calCard?.set_style(`${k.card} padding: 14px 16px 16px 16px;`);
        this._cityLabel?.set_style(`font-size: 11px; font-weight: 700; color: ${k.city};`);
        this._dial?.queue_repaint();
        if (this._grid)
            this._fillCalendar(GLib.DateTime.new_now_local());
    }

    // ------------------------------------------------------------------------------------------ 1. no overview at sign-in
    _noOverview() {
        if (!Main.layoutManager._startingUp)
            return;
        this._hadOverview = Main.sessionMode.hasOverview;
        Main.sessionMode.hasOverview = false;
        this._connect(Main.layoutManager, 'startup-complete', () => {
            Main.sessionMode.hasOverview = true;
            if (Main.overview.visible)
                Main.overview.hide();
        });
    }

    // ------------------------------------------------------------------------------------------ 2. app name and menus
    _focusWindow() {
        const w = global.display.focus_window;
        return w && w.get_window_type() !== Meta.WindowType.DESKTOP ? w : null;
    }

    _focusApp() {
        return this._tracker?.focus_app ?? null;
    }

    _menus() {
        this._tracker = Shell.WindowTracker.get_default();
        this._buttons = [];

        const make = (role, text, bold, fill) => {
            const b = new PanelMenu.Button(0.0, role, false);
            const l = new St.Label({text, y_align: Clutter.ActorAlign.CENTER, style: bold ? 'font-weight: 700;' : ''});
            b.add_child(l);
            // GNOME never opens a menu that has no items. The first version put the items in AFTER the menu had opened, so the
            // menu stayed empty, stayed shut, and none of these buttons did anything. Now the items go in just BEFORE each opening
            // (also: they always match the app and the window in front).
            const menu = b.menu;
            const open = menu.open.bind(menu);
            menu.open = animate => {
                tryDo(`${role} items`, () => {
                    menu.removeAll();
                    fill(menu);
                });
                open(animate);
            };
            Main.panel.addToStatusArea(`avyx-${role}`, b, 1 + this._buttons.length, 'left');
            this._buttons.push(b);
            b._avyxRole = role;
            return {b, l};
        };
        const item = (menu, title, f) => menu.addAction(title, () => tryDo(title, f));
        const sep = menu => menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        const showApps = () => Main.overview.showApps();
        const settings = () => {
            const s = Shell.AppSystem.get_default().lookup_app('org.gnome.Settings.desktop');
            if (s) s.activate();
        };

        this._app = make('appmenu', 'Desktop', true, menu => {
            const app = this._focusApp();
            const win = this._focusWindow();
            if (app && win) {
                if (app.can_open_new_window())
                    item(menu, 'New Window', () => app.open_new_window(-1));
                item(menu, `Hide ${appTitle(app)}`, () => app.get_windows().forEach(w => w.minimize()));
                sep(menu);
                item(menu, `Quit ${appTitle(app)}`, () => app.request_quit());
            } else {
                item(menu, 'Show All Applications', showApps);
                item(menu, 'System Settings', settings);
            }
        });
        this._file = make('file', 'File', false, menu => {
            const app = this._focusApp();
            const win = this._focusWindow();
            if (app && app.can_open_new_window())
                item(menu, 'New Window', () => app.open_new_window(-1));
            if (win)
                item(menu, 'Close Window', () => win.delete(global.get_current_time()));
            if (!win || !app)
                item(menu, 'Show All Applications', showApps);
        });
        const K = Clutter;
        this._edit = make('edit', 'Edit', false, menu => {
            item(menu, 'Undo', () => this._keys([K.KEY_Control_L, K.KEY_z]));
            item(menu, 'Redo', () => this._keys([K.KEY_Control_L, K.KEY_Shift_L, K.KEY_z]));
            sep(menu);
            item(menu, 'Cut', () => this._keys([K.KEY_Control_L, K.KEY_x]));
            item(menu, 'Copy', () => this._keys([K.KEY_Control_L, K.KEY_c]));
            item(menu, 'Paste', () => this._keys([K.KEY_Control_L, K.KEY_v]));
            item(menu, 'Select All', () => this._keys([K.KEY_Control_L, K.KEY_a]));
        });
        this._view = make('view', 'View', false, menu => {
            const win = this._focusWindow();
            if (win)
                item(menu, win.is_fullscreen() ? 'Exit Full Screen' : 'Enter Full Screen', () => {
                    if (win.is_fullscreen()) win.unmake_fullscreen(); else win.make_fullscreen();
                });
            sep(menu);
            item(menu, 'Zoom In', () => this._keys([K.KEY_Control_L, K.KEY_plus]));
            item(menu, 'Zoom Out', () => this._keys([K.KEY_Control_L, K.KEY_minus]));
            item(menu, 'Actual Size', () => this._keys([K.KEY_Control_L, K.KEY_0]));
        });
        this._go = make('go', 'Go', false, menu => {
            const places = [
                ['Home', GLib.get_home_dir()],
                ['Desktop', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_DESKTOP)],
                ['Documents', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_DOCUMENTS)],
                ['Downloads', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_DOWNLOAD)],
                ['Pictures', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_PICTURES)],
                ['Music', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_MUSIC)],
                ['Videos', GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_VIDEOS)],
            ];
            for (const [name, path] of places) {
                if (path)
                    item(menu, name, () => Gio.AppInfo.launch_default_for_uri(Gio.File.new_for_path(path).get_uri(), global.create_app_launch_context(0, -1)));
            }
            sep(menu);
            item(menu, 'Trash', () => Gio.AppInfo.launch_default_for_uri('trash:///', global.create_app_launch_context(0, -1)));
        });
        this._window = make('window', 'Window', false, menu => {
            const win = this._focusWindow();
            if (!win) {
                item(menu, 'No window is open', () => {});
                return;
            }
            item(menu, 'Minimize', () => win.minimize());
            const maxed = win.maximized_horizontally && win.maximized_vertically;
            item(menu, maxed ? 'Restore' : 'Zoom', () => {
                if (maxed) {
                    try { win.unmaximize(Meta.MaximizeFlags.BOTH); } catch (_e) { win.unmaximize(); }
                } else {
                    try { win.maximize(Meta.MaximizeFlags.BOTH); } catch (_e) { win.maximize(); }
                }
            });
            sep(menu);
            item(menu, 'Close Window', () => win.delete(global.get_current_time()));
        });
        this._help = make('help', 'Help', false, menu => {
            item(menu, 'Search Applications', () => Main.overview.show());
            item(menu, 'Show All Applications', showApps);
            item(menu, 'System Settings', settings);
        });

        const update = () => {
            // Opening one of these menus takes the keyboard focus away from the app (GNOME's menu grab). Without this line the bar
            // then read "Desktop" and hid Edit, View and Window: the very button that was being opened, so its menu never showed
            // (found by the lab: the menu opened and shut within the same moment). While a menu is open the bar stays as it was.
            if (this._buttons.some(x => x.menu.isOpen))
                return;
            const app = this._focusApp();
            this._app.l.text = app ? appTitle(app) : 'Desktop';
            // like the AVYX Desktop: with nothing open the bar reads  Desktop  File  Go  Help
            const hasWin = !!(app && this._focusWindow());
            for (const m of [this._edit, this._view, this._window])
                m.b.visible = m.b.container.visible = hasWin;
        };
        this._connect(this._tracker, 'notify::focus-app', update);
        this._connect(global.display, 'notify::focus-window', update);
        // when a menu has shut, catch up with whatever changed while it was open (focus is given back to the window a moment later)
        for (const b of this._buttons) {
            this._connect(b.menu, 'open-state-changed', (_m, open) => {
                if (open)
                    return;
                const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 300, () => {
                    tryDo('catch up', update);
                    return GLib.SOURCE_REMOVE;
                });
                this._sources.push(id);
            });
        }
        update();
    }

    // Sends a key combination to the window that has the focus (what Edit and View > Zoom do). The menu has to close first.
    _keys(keys) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 160, () => {
            tryDo('keys', () => {
                const backend = global.stage?.context?.get_backend?.() ?? Clutter.get_default_backend();
                this._vdev ??= backend.get_default_seat().create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
                const t = GLib.get_monotonic_time();
                for (const k of keys)
                    this._vdev.notify_keyval(t, k, Clutter.KeyState.PRESSED);
                for (const k of [...keys].reverse())
                    this._vdev.notify_keyval(t + 1000, k, Clutter.KeyState.RELEASED);
            });
            return GLib.SOURCE_REMOVE;
        });
        this._sources.push(id);
    }

    // ------------------------------------------------------------------------------------------ 3. clock on the right
    _moveClock() {
        const dm = Main.panel.statusArea.dateMenu;
        this._clock = dm.container;
        this._clockParent = this._clock.get_parent();
        if (this._clockParent && this._clockParent !== Main.panel._rightBox) {
            this._clockParent.remove_child(this._clock);
            Main.panel._rightBox.add_child(this._clock);
        } else {
            this._clock = null;
        }
    }

    // ------------------------------------------------------------------------------------------ 4. desktop widgets
    _widgets() {
        // ---- analogue clock
        const k = this._look();
        this._clockCard = new St.BoxLayout({vertical: true, reactive: false, width: COLUMN, style: `${k.card} padding: 12px 16px 14px 16px;`});
        let zone = 'UTC';
        try { zone = GLib.TimeZone.new_local().get_identifier(); } catch (_e) { /* keep UTC */ }
        let city = zone.split('/').pop().replace(/_/g, ' ');
        city = (CITY[city] ?? city).toUpperCase();
        this._cityLabel = new St.Label({text: city, style: `font-size: 11px; font-weight: 700; color: ${k.city};`});
        this._clockCard.add_child(this._cityLabel);
        this._dial = new St.DrawingArea({width: 112, height: 112, x_align: Clutter.ActorAlign.CENTER});
        this._dial.connect('repaint', area => tryDo('dial', () => this._drawDial(area)));
        this._clockCard.add_child(this._dial);

        // ---- month calendar
        this._calCard = new St.BoxLayout({vertical: true, reactive: false, width: COLUMN, style: `${k.card} padding: 14px 16px 16px 16px;`});
        this._monthLabel = new St.Label({style: 'font-size: 11px; font-weight: 700; color: #ff3b30; padding-bottom: 6px;'});
        this._calCard.add_child(this._monthLabel);
        this._grid = new St.Widget({layout_manager: new Clutter.GridLayout(), x_align: Clutter.ActorAlign.CENTER});
        this._calCard.add_child(this._grid);

        for (const a of [this._clockCard, this._calCard]) {
            Main.layoutManager._backgroundGroup.add_child(a);
            this._actors.push(a);
        }
        this._shownDay = -1;
        this._tick();
        this._timer(1, () => this._tick());
        this._connect(Main.layoutManager, 'monitors-changed', () => this._place());
        if (this._iface)
            this._connect(this._iface, 'changed::color-scheme', () => tryDo('restyle', () => this._restyle()));
    }

    _place() {
        const m = Main.layoutManager.primaryMonitor;
        if (!m || !this._clockCard)
            return;
        const right = m.x + m.width - 26;
        const [, cw] = this._clockCard.get_preferred_width(-1);
        const [, kw] = this._calCard.get_preferred_width(-1);
        this._clockCard.set_position(Math.round(right - cw), m.y + 62);
        const [, ch] = this._clockCard.get_preferred_height(-1);
        this._calCard.set_position(Math.round(right - kw), m.y + 62 + ch + 14);
    }

    _tick() {
        this._dial?.queue_repaint();
        const now = GLib.DateTime.new_now_local();
        const day = now.get_year() * 1000 + now.get_day_of_year();
        if (day !== this._shownDay) {
            this._shownDay = day;
            this._fillCalendar(now);
        }
        this._place();
    }

    _fillCalendar(now) {
        this._grid.destroy_all_children();
        const y = now.get_year(), mo = now.get_month();
        this._monthLabel.text = `${MONTHS[mo - 1]} ${y}`;
        const lay = this._grid.layout_manager;
        const cell = (text, col, row, style, round = false) => {
            // a fixed 40 x 26 cell; today's number sits in a red circle
            const l = new St.Label({text, x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                style: `${round ? 'width: 26px; height: 26px; border-radius: 13px;' : 'width: 40px; height: 26px;'} text-align: center; font-size: 12px; ${style}`});
            const box = new St.Bin({width: 40, height: 26, child: l});
            lay.attach(box, col, row, 1, 1);
        };
        const k = this._look();
        ['S', 'M', 'T', 'W', 'T', 'F', 'S'].forEach((d, i) => cell(d, i, 0, `font-weight: 700; color: ${k.weekday};`));
        const first = GLib.DateTime.new_local(y, mo, 1, 0, 0, 0);
        const lead = first.get_day_of_week() % 7;               // Sunday = 0
        const days = GLib.Date.get_days_in_month(mo, y);
        for (let d = 1; d <= days; d++) {
            const i = lead + d - 1;
            const today = d === now.get_day_of_month();
            cell(`${d}`, i % 7, 1 + Math.floor(i / 7), today
                ? 'background-color: #ff3b30; color: #ffffff; font-weight: 700;'
                : (i % 7 === 0 || i % 7 === 6 ? `color: ${k.weekend};` : `color: ${k.day};`), today);
        }
    }

    _drawDial(area) {
        const cr = area.get_context();
        const [w, h] = area.get_surface_size();
        const cx = w / 2, cy = h / 2, r = Math.min(w, h) / 2 - 2;
        const now = GLib.DateTime.new_now_local();
        const sec = now.get_second() + now.get_microsecond() / 1e6;
        const min = now.get_minute() + sec / 60;
        const hr = (now.get_hour() % 12) + min / 60;
        const k = this._look();
        const [ir, ig, ib] = k.ink;
        cr.setLineCap(1);
        // face
        cr.setSourceRGBA(...k.face);
        cr.arc(cx, cy, r, 0, 2 * Math.PI);
        cr.fill();
        cr.setSourceRGBA(...k.rim);
        cr.setLineWidth(1);
        cr.arc(cx, cy, r, 0, 2 * Math.PI);
        cr.stroke();
        // ticks
        for (let i = 0; i < 60; i++) {
            const a = i * Math.PI / 30, big = i % 5 === 0;
            const r1 = r - (big ? 9 : 4);
            cr.setLineWidth(big ? 2 : 1);
            cr.setSourceRGBA(ir, ig, ib, big ? 0.85 : 0.35);
            cr.moveTo(cx + Math.sin(a) * r1, cy - Math.cos(a) * r1);
            cr.lineTo(cx + Math.sin(a) * r, cy - Math.cos(a) * r);
            cr.stroke();
        }
        // numerals
        cr.selectFontFace('Inter', 0, 0);
        cr.setFontSize(11);
        cr.setSourceRGBA(ir, ig, ib, 0.9);
        for (let n = 1; n <= 12; n++) {
            const a = n * Math.PI / 6, rr = r - 20;
            const t = `${n}`, e = cr.textExtents(t);
            cr.moveTo(cx + Math.sin(a) * rr - e.width / 2 - e.xBearing, cy - Math.cos(a) * rr - e.height / 2 - e.yBearing);
            cr.showText(t);
        }
        const hand = (angle, len, width, rgb) => {
            cr.setLineWidth(width);
            cr.setSourceRGBA(rgb[0], rgb[1], rgb[2], 1);
            cr.moveTo(cx - Math.sin(angle) * len * 0.12, cy + Math.cos(angle) * len * 0.12);
            cr.lineTo(cx + Math.sin(angle) * len, cy - Math.cos(angle) * len);
            cr.stroke();
        };
        hand(hr * Math.PI / 6, r * 0.5, 3.5, k.ink);
        hand(min * Math.PI / 30, r * 0.76, 2.5, k.ink);
        hand(sec * Math.PI / 30, r * 0.84, 1.3, [1, 0.62, 0.08]);
        cr.setSourceRGBA(1, 0.62, 0.08, 1);
        cr.arc(cx, cy, 3, 0, 2 * Math.PI);
        cr.fill();
        cr.$dispose();
    }

    // ------------------------------------------------------------------------------------------ 5. search pill
    _pill() {
        // like the pill of the AVYX Desktop: magnifier, "Search or Ask", and the microphone button
        const capsule = new St.BoxLayout({width: 250, reactive: false,
            style: 'background-color: rgba(30,32,38,0.70); border: 1px solid rgba(255,255,255,0.16); border-radius: 99px; ' +
                   'padding: 3px 6px 3px 18px; box-shadow: 0 6px 20px rgba(0,0,0,0.28);'});
        const row = new St.BoxLayout({style: 'spacing: 8px;', x_expand: true});
        row.add_child(new St.Icon({icon_name: 'system-search-symbolic', icon_size: 13, y_align: Clutter.ActorAlign.CENTER,
            style: 'color: rgba(255,255,255,0.80);'}));
        row.add_child(new St.Label({text: 'Search or Ask', y_align: Clutter.ActorAlign.CENTER,
            style: 'font-size: 12px; color: rgba(255,255,255,0.80);'}));
        const search = new St.Button({child: row, x_expand: true, x_align: Clutter.ActorAlign.FILL, reactive: true, can_focus: true,
            track_hover: true, style: 'padding: 3px 0;'});
        search.connect('clicked', () => Main.overview.show());
        const mic = new St.Button({reactive: true, can_focus: true, track_hover: true, x_align: Clutter.ActorAlign.END,
            child: new St.Icon({icon_name: 'audio-input-microphone-symbolic', icon_size: 13, style: 'color: rgba(255,255,255,0.80);'}),
            style: 'padding: 3px 8px; border-radius: 99px;'});
        mic.connect('clicked', () => tryDo('microphone', () => GLib.spawn_command_line_async('wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle')));
        capsule.add_child(search);
        capsule.add_child(mic);
        this._pillBtn = capsule;
        Main.layoutManager.addChrome(this._pillBtn, {affectsInputRegion: true, trackFullscreen: true});
        this._actors.push(this._pillBtn);
        const place = () => {
            const m = Main.layoutManager.primaryMonitor;
            if (!m) return;
            const [, w] = this._pillBtn.get_preferred_width(-1);
            this._pillBtn.set_position(Math.round(m.x + (m.width - w) / 2), m.y + Main.panel.height + 6);
        };
        const decide = () => {
            place();
            const b = this._pillBtn;
            let hide = Main.overview.visible;
            if (!hide) {
                const ws = global.workspace_manager.get_active_workspace();
                const x1 = b.x, y1 = b.y, x2 = b.x + b.width, y2 = b.y + b.height;
                for (const a of global.get_window_actors()) {
                    const w = a.meta_window;
                    if (!w || w.minimized || w.get_window_type() !== Meta.WindowType.NORMAL || !w.located_on_workspace(ws))
                        continue;
                    const r = w.get_frame_rect();
                    if (r.x < x2 && r.x + r.width > x1 && r.y < y2 && r.y + r.height > y1) {
                        hide = true;
                        break;
                    }
                }
            }
            b.visible = !hide;
        };
        place();
        this._timer(1, decide);
        this._connect(Main.overview, 'showing', decide);
        this._connect(Main.overview, 'hiding', decide);
    }

    // ------------------------------------------------------------------------------------------ 6. what the top bar did (journal) and the self test
    // One journal line each time a top bar menu (or the Overview) opens: the test machine and a person with a problem can see it.
    _logOpens() {
        const note = (id, items) => {
            console.log(`avyx-mac: ${id} opened (${items} items)`);
            // in the build machine the same line goes to a file too (the journal may be filtered)
            if (GLib.file_test('/run/avyx-ci', GLib.FileTest.EXISTS))
                tryDo('opens log', () => {
                    GLib.mkdir_with_parents(PROBE_DIR, 0o700);
                    appendLine(GLib.build_filenamev([PROBE_DIR, 'opens.log']), `${id} ${items}`);
                });
        };
        const watch = (id, menu) => {
            if (menu)
                this._connect(menu, 'open-state-changed', (_m, open) => {
                    if (open) {
                        note(id, menu.box?.get_n_children?.() ?? '?');
                    } else {
                        console.log(`avyx-mac: ${id} closed`);
                        if (GLib.file_test('/run/avyx-ci', GLib.FileTest.EXISTS))
                            tryDo('closes log', () => appendLine(GLib.build_filenamev([PROBE_DIR, 'opens.log']), `${id} closed`));
                    }
                });
        };
        for (const b of this._buttons ?? [])
            watch(b._avyxRole, b.menu);
        watch('quicksettings', Main.panel.statusArea.quickSettings?.menu);
        watch('datemenu', Main.panel.statusArea.dateMenu?.menu);
        this._connect(Main.overview, 'showing', () => note('activities', 'overview'));
    }

    // In the build machine only: a file that says "the top bar is built and shows N menu buttons". The test agent and the lab wait for it.
    _readyMark() {
        if (!GLib.file_test('/run/avyx-ci', GLib.FileTest.EXISTS))
            return;
        GLib.mkdir_with_parents(PROBE_DIR, 0o700);
        writeText(GLib.build_filenamev([PROBE_DIR, 'ready']), `buttons=${(this._buttons ?? []).length}\n`);
    }

    // The build machine asks for the self test by creating <runtime dir>/avyx-probe/request. It is only honoured inside the test VM.
    _probeCheck() {
        if (this._probing)
            return;
        const request = GLib.build_filenamev([PROBE_DIR, 'request']);
        if (!GLib.file_test(request, GLib.FileTest.EXISTS) || !GLib.file_test('/run/avyx-ci', GLib.FileTest.EXISTS))
            return;
        tryDo('probe request', () => Gio.File.new_for_path(request).delete(null));
        this._probing = true;
        this._probeRun().catch(e => {
            console.error(`avyx-mac: self test: ${e}`);
            tryDo('probe result', () => writeText(GLib.build_filenamev([PROBE_DIR, 'result.json']), JSON.stringify({error: `${e}`, results: []})));
        }).finally(() => {
            this._probing = false;
        });
    }

    // Moves a virtual mouse onto every button of the top bar, clicks it, and records whether its menu (or the Overview) really opened.
    // The click goes through the same input path as a real mouse (picking, grabs), so a button that is covered or dead fails here.
    async _probeRun() {
        GLib.mkdir_with_parents(PROBE_DIR, 0o700);
        const progress = GLib.build_filenamev([PROBE_DIR, 'progress.log']);
        tryDo('progress reset', () => writeText(progress, ''));
        const stage = global.stage;
        const backend = stage?.context?.get_backend?.() ?? Clutter.get_default_backend();
        const mouse = backend.get_default_seat().create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const panel = Main.panel;
        const sa = panel.statusArea;
        const targets = [
            {id: 'activities', actor: sa.activities, isOpen: () => Main.overview.visible, close: () => Main.overview.hide()},
        ];
        for (const b of this._buttons ?? [])
            targets.push({id: b._avyxRole, actor: b, isOpen: () => b.menu.isOpen, close: () => b.menu.close(false), items: () => b.menu.box.get_n_children()});
        for (const id of ['quickSettings', 'dateMenu']) {
            const a = sa[id];
            if (a)
                targets.push({id: id.toLowerCase(), actor: a, isOpen: () => a.menu.isOpen, close: () => a.menu.close(false), items: () => a.menu.box?.get_n_children?.() ?? -1});
        }
        const results = [];
        const click = async (cx, cy) => {
            mouse.notify_absolute_motion(GLib.get_monotonic_time(), cx, cy);
            await sleepMs(300);
            mouse.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
            await sleepMs(60);
            mouse.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
        };
        for (const t of targets) {
            const a = t.actor;
            const entry = {id: t.id, visible: !!(a && a.visible && a.mapped), opened: false};
            if (entry.visible) {
                const [x, y] = a.get_transformed_position();
                const [w, h] = a.get_transformed_size();
                entry.x = Math.round(x + w / 2);
                entry.y = Math.round(y + h / 2);
                entry.w = Math.round(w);
                entry.h = Math.round(h);
                await click(entry.x, entry.y);
                await sleepMs(1000);
                entry.opened = !!t.isOpen();
                entry.items = t.items ? t.items() : -1;
                appendLine(progress, `${entry.opened ? 'opened' : 'NOT_OPENED'} ${t.id} x=${entry.x} y=${entry.y} items=${entry.items}`);
                await sleepMs(2200);      // the build machine photographs the open menu now
                tryDo(`close ${t.id}`, () => t.close());
                await sleepMs(700);
            } else {
                appendLine(progress, `hidden ${t.id}`);
            }
            results.push(entry);
        }
        const m = Main.layoutManager.primaryMonitor;
        mouse.notify_absolute_motion(GLib.get_monotonic_time(), Math.round(m.x + m.width / 2), Math.round(m.y + m.height / 2));
        writeText(GLib.build_filenamev([PROBE_DIR, 'result.json']), JSON.stringify({screen: {w: m.width, h: m.height}, panel_h: panel.height, results}));
        appendLine(progress, 'finished');
    }

    // ------------------------------------------------------------------------------------------ teardown
    disable() {
        for (const [o, id] of this._ids ?? [])
            tryDo('disconnect', () => o.disconnect(id));
        this._ids = [];
        for (const s of this._sources ?? [])
            tryDo('source', () => GLib.source_remove(s));
        this._sources = [];
        if (this._hadOverview !== null)
            Main.sessionMode.hasOverview = this._hadOverview;
        for (const a of this._actors ?? [])
            tryDo('actor', () => a.destroy());
        this._actors = [];
        for (const b of this._buttons ?? [])
            tryDo('button', () => b.destroy());
        this._buttons = [];
        if (this._clock && this._clockParent) {
            tryDo('restore clock', () => {
                Main.panel._rightBox.remove_child(this._clock);
                this._clockParent.add_child(this._clock);
            });
        }
        this._clock = null;
        this._clockParent = null;
        this._tracker = null;
        this._vdev = null;
        this._dial = null;
        this._grid = null;
    }
}
