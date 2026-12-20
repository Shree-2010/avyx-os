// AVYX Mac behaviour for GNOME Shell 48. It gives GNOME the top bar, the widgets and the behaviour of the AVYX Desktop:
//   1. GNOME opens the Overview after sign-in; here the desktop is shown instead.
//   2. Top bar, left: the AVYX wordmark (the shell theme), then the name of the active app (bold) with its menu, and the
//      File, Window and Help menus. Every item does something real: it acts on the active app or window.
//   3. The clock sits on the right, after the status icons.
//   4. Desktop widgets: an analogue clock and a month calendar on the right of the desktop.
//   5. A "Search for App" pill under the top bar (it hides itself when a window is under it); it opens the app search.
import Clutter from 'gi://Clutter';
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
const CARD = 'background-color: rgba(246,246,248,0.80); border: 1px solid rgba(255,255,255,0.65); border-radius: 22px; ' +
             'box-shadow: 0 8px 30px rgba(0,0,0,0.35);';

function tryDo(what, f) {
    try {
        f();
    } catch (e) {
        console.error(`avyx-mac: ${what}: ${e}`);
    }
}

export default class AvyxMac extends Extension {
    enable() {
        this._ids = [];        // [object, signal id]
        this._sources = [];    // GLib source ids
        this._actors = [];     // actors added to the shell
        this._hadOverview = null;

        tryDo('overview', () => this._noOverview());
        tryDo('menus', () => this._menus());
        tryDo('clock', () => this._moveClock());
        tryDo('widgets', () => this._widgets());
        tryDo('pill', () => this._pill());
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
            b.menu.connect('open-state-changed', (_m, open) => {
                if (open) {
                    b.menu.removeAll();
                    fill(b.menu);
                }
            });
            Main.panel.addToStatusArea(`avyx-${role}`, b, 1 + this._buttons.length, 'left');
            this._buttons.push(b);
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
                item(menu, `Hide ${app.get_name()}`, () => app.get_windows().forEach(w => w.minimize()));
                sep(menu);
                item(menu, `Quit ${app.get_name()}`, () => app.request_quit());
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
            item(menu, win.is_fullscreen() ? 'Exit Full Screen' : 'Enter Full Screen', () => {
                if (win.is_fullscreen()) win.unmake_fullscreen(); else win.make_fullscreen();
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
            const app = this._focusApp();
            this._app.l.text = app ? app.get_name() : 'Desktop';
        };
        this._connect(this._tracker, 'notify::focus-app', update);
        update();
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
        this._clockCard = new St.BoxLayout({vertical: true, reactive: false, style: `${CARD} padding: 12px 14px;`});
        let zone = 'UTC';
        try { zone = GLib.TimeZone.new_local().get_identifier(); } catch (_e) { /* keep UTC */ }
        let city = zone.split('/').pop().replace(/_/g, ' ');
        city = (CITY[city] ?? city).toUpperCase();
        this._clockCard.add_child(new St.Label({text: city, style: 'font-size: 11px; font-weight: 700; color: rgba(0,0,0,0.55);'}));
        this._dial = new St.DrawingArea({width: 124, height: 124, x_align: Clutter.ActorAlign.CENTER});
        this._dial.connect('repaint', area => tryDo('dial', () => this._drawDial(area)));
        this._clockCard.add_child(this._dial);

        // ---- month calendar
        this._calCard = new St.BoxLayout({vertical: true, reactive: false, style: `${CARD} padding: 14px 18px;`});
        this._monthLabel = new St.Label({style: 'font-size: 11px; font-weight: 700; color: #ff3b30; padding-bottom: 6px;'});
        this._calCard.add_child(this._monthLabel);
        this._grid = new St.Widget({layout_manager: new Clutter.GridLayout()});
        this._calCard.add_child(this._grid);

        for (const a of [this._clockCard, this._calCard]) {
            Main.layoutManager._backgroundGroup.add_child(a);
            this._actors.push(a);
        }
        this._shownDay = -1;
        this._tick();
        this._timer(1, () => this._tick());
        this._connect(Main.layoutManager, 'monitors-changed', () => this._place());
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
        const cell = (text, col, row, style) => {
            const l = new St.Label({text, x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
                style: `width: 30px; height: 24px; text-align: center; font-size: 12px; ${style}`});
            lay.attach(l, col, row, 1, 1);
        };
        ['S', 'M', 'T', 'W', 'T', 'F', 'S'].forEach((d, i) => cell(d, i, 0, 'font-weight: 700; color: rgba(0,0,0,0.45);'));
        const first = GLib.DateTime.new_local(y, mo, 1, 0, 0, 0);
        const lead = first.get_day_of_week() % 7;               // Sunday = 0
        const days = GLib.Date.get_days_in_month(mo, y);
        for (let d = 1; d <= days; d++) {
            const i = lead + d - 1;
            const today = d === now.get_day_of_month();
            cell(`${d}`, i % 7, 1 + Math.floor(i / 7), today
                ? 'background-color: #ff3b30; color: #ffffff; border-radius: 12px; font-weight: 700;'
                : 'color: rgba(0,0,0,0.82);');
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
        cr.setLineCap(1);
        // ticks
        for (let i = 0; i < 60; i++) {
            const a = i * Math.PI / 30, big = i % 5 === 0;
            const r1 = r - (big ? 9 : 4);
            cr.setLineWidth(big ? 2 : 1);
            cr.setSourceRGBA(0.1, 0.1, 0.12, big ? 0.85 : 0.35);
            cr.moveTo(cx + Math.sin(a) * r1, cy - Math.cos(a) * r1);
            cr.lineTo(cx + Math.sin(a) * r, cy - Math.cos(a) * r);
            cr.stroke();
        }
        // numerals
        cr.selectFontFace('Inter', 0, 0);
        cr.setFontSize(11);
        cr.setSourceRGBA(0.1, 0.1, 0.12, 0.9);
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
        hand(hr * Math.PI / 6, r * 0.5, 3.5, [0.1, 0.1, 0.12]);
        hand(min * Math.PI / 30, r * 0.76, 2.5, [0.1, 0.1, 0.12]);
        hand(sec * Math.PI / 30, r * 0.84, 1.2, [1, 0.23, 0.19]);
        cr.setSourceRGBA(1, 0.23, 0.19, 1);
        cr.arc(cx, cy, 3, 0, 2 * Math.PI);
        cr.fill();
        cr.$dispose();
    }

    // ------------------------------------------------------------------------------------------ 5. search pill
    _pill() {
        const box = new St.BoxLayout({style: 'spacing: 8px;'});
        box.add_child(new St.Icon({icon_name: 'system-search-symbolic', icon_size: 13, style: 'color: rgba(255,255,255,0.85);'}));
        box.add_child(new St.Label({text: 'Search for App', y_align: Clutter.ActorAlign.CENTER,
            style: 'font-size: 12px; color: rgba(255,255,255,0.85);'}));
        this._pillBtn = new St.Button({child: box, reactive: true, can_focus: true, track_hover: true,
            style: 'background-color: rgba(24,24,28,0.66); border: 1px solid rgba(255,255,255,0.16); border-radius: 99px; ' +
                   'padding: 5px 22px; box-shadow: 0 6px 20px rgba(0,0,0,0.30);'});
        this._pillBtn.connect('clicked', () => Main.overview.show());
        Main.layoutManager.addChrome(this._pillBtn, {affectsInputRegion: true, trackFullscreen: true});
        this._actors.push(this._pillBtn);
        const place = () => {
            const m = Main.layoutManager.primaryMonitor;
            if (!m) return;
            const [, w] = this._pillBtn.get_preferred_width(-1);
            this._pillBtn.set_position(Math.round(m.x + (m.width - w) / 2), m.y + Main.panel.height + 8);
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

    // ------------------------------------------------------------------------------------------ teardown
    disable() {
        for (const [o, id] of this._ids ?? [])
            tryDo('disconnect', () => o.disconnect(id));
        this._ids = [];
        for (const s of this._sources ?? [])
            GLib.source_remove(s);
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
        this._dial = null;
        this._grid = null;
    }
}
