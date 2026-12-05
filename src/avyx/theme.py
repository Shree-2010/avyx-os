"""CSS for the AVYX shell and apps (dark glass, orange accent, Inter)."""
import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

from .config import px  # noqa: E402

TEXT = "#f6f1ff"
DIM = "rgba(246,241,255,0.62)"
ACC = "#ff8a1f"


def build_css():
    return f"""
* {{ font-family: Inter, "Noto Sans", "DejaVu Sans", sans-serif; }}
window.avyx-layer, window.avyx-layer > * {{ background: transparent; color: {TEXT}; }}
window.avyx-layer label {{ color: inherit; }}

button.avx {{ all: unset; color: {TEXT}; }}
button.avx:focus-visible {{ outline: 2px solid rgba(255,138,31,0.7); outline-offset: -2px; }}

/* ---------------------------------------------------------------- top bar */
.topbar {{ background: rgba(14,11,24,0.66); border-bottom: 1px solid rgba(255,255,255,0.07); }}
.topbar label {{ font-size: {px(13)}px; font-weight: 600; }}
.brand-text {{ font-size: {px(13)}px; font-weight: 700; letter-spacing: {px(4)}px; }}
.brand-sep {{ background: rgba(255,255,255,0.16); min-width: 1px; margin: {px(7)}px {px(12)}px; }}
button.menu {{ padding: 0 {px(11)}px; border-radius: {px(7)}px; min-height: {px(22)}px; }}
button.menu label {{ font-size: {px(13)}px; font-weight: 500; }}
button.menu.app label {{ font-weight: 700; }}
button.menu:hover, button.menu.open {{ background: rgba(255,255,255,0.12); }}
button.status {{ padding: 0 {px(9)}px; border-radius: {px(7)}px; min-height: {px(22)}px; }}
button.status:hover {{ background: rgba(255,255,255,0.12); }}
.pill {{ background: rgba(0,0,0,0.55); border: 1px solid rgba(255,255,255,0.10); border-radius: 99px; padding: 0 {px(14)}px; min-height: {px(20)}px; }}
.pill label {{ font-size: {px(12)}px; font-weight: 600; }}

/* ---------------------------------------------------------------- popovers & menus */
popover > contents {{ background: rgba(26,20,40,0.94); color: {TEXT}; border: 1px solid rgba(255,255,255,0.12);
    border-radius: {px(12)}px; padding: {px(6)}px; box-shadow: 0 {px(14)}px {px(40)}px rgba(0,0,0,0.55); }}
popover arrow {{ background: transparent; }}
button.mi {{ all: unset; padding: {px(7)}px {px(12)}px; border-radius: {px(7)}px; min-width: {px(170)}px; color: {TEXT}; }}
button.mi:hover {{ background: rgba(255,138,31,0.85); color: #1b1020; }}
button.mi label {{ font-size: {px(13)}px; font-weight: 500; }}
button.mi .key {{ opacity: 0.55; font-size: {px(12)}px; }}
separator.mi {{ background: rgba(255,255,255,0.12); min-height: 1px; margin: {px(4)}px {px(6)}px; }}

/* ---------------------------------------------------------------- desktop */
.desk-icon label {{ font-size: {px(13)}px; font-weight: 500; color: #fff; text-shadow: 0 1px {px(4)}px rgba(0,0,0,0.9), 0 0 {px(2)}px rgba(0,0,0,0.9); }}
.desk-icon:hover {{ background: rgba(255,255,255,0.10); border-radius: {px(10)}px; }}

.card label {{ color: {TEXT}; }}
.time-big {{ font-size: {px(46)}px; font-weight: 500; }}
.time-ampm {{ font-size: {px(19)}px; font-weight: 500; margin-bottom: {px(7)}px; margin-left: {px(4)}px; }}
.card-date {{ font-size: {px(14)}px; color: rgba(246,241,255,0.85); }}
.card-loc {{ font-size: {px(13)}px; color: rgba(246,241,255,0.82); }}
.temp {{ font-size: {px(21)}px; font-weight: 600; }}
.cond {{ font-size: {px(13)}px; color: {DIM}; }}
.quote {{ font-size: {px(18)}px; font-weight: 500; line-height: 1.25; }}
.quote-by {{ font-size: {px(12)}px; color: {DIM}; letter-spacing: {px(1)}px; }}
.vsep {{ background: rgba(255,255,255,0.14); min-width: 1px; }}
.hsep {{ background: rgba(255,255,255,0.12); min-height: 1px; }}
.track-title {{ font-size: {px(15)}px; font-weight: 500; }}
.track-artist {{ font-size: {px(13)}px; color: {DIM}; }}
button.ctl {{ all: unset; color: rgba(246,241,255,0.9); padding: {px(6)}px; border-radius: 99px; }}
button.ctl:hover {{ background: rgba(255,255,255,0.12); }}
button.playbtn {{ all: unset; background: linear-gradient(#ffa23a, #ff6a10); border-radius: 99px; min-width: {px(40)}px; min-height: {px(40)}px;
    box-shadow: 0 0 {px(14)}px rgba(255,120,20,0.75); color: #fff; }}
.mon-title {{ font-size: {px(14)}px; font-weight: 500; }}
.mon-name, .mon-val {{ font-size: {px(13)}px; font-weight: 500; }}
progressbar.mon {{ min-height: {px(8)}px; }}
progressbar.mon progress {{ margin: 0; min-width: 0; }}
progressbar.mon trough {{ background: rgba(255,255,255,0.12); border-radius: 99px; min-height: {px(8)}px; border: none; }}
progressbar.mon progress {{ border-radius: 99px; min-height: {px(8)}px; border: none; }}
progressbar.cpu progress {{ background: linear-gradient(90deg, #ff9a2e, #ff7a1a); }}
progressbar.ram progress {{ background: linear-gradient(90deg, #1aa0ff, #0a84ff); }}
progressbar.sto progress {{ background: linear-gradient(90deg, #b56cff, #8e4ff0); }}
.big-quote {{ font-size: {px(21)}px; font-weight: 600; }}

.accent-glyph {{ color: {ACC}; }}
.accent-line {{ background: linear-gradient(90deg, #ff9a2e, #ff6a10); border-radius: 99px; }}
picture.art {{ border-radius: {px(14)}px; }}

/* ---------------------------------------------------------------- launcher */
.search-field {{ background: rgba(255,255,255,0.08); border: 1px solid rgba(255,255,255,0.14); border-radius: 99px; padding: 0 {px(14)}px; min-height: {px(38)}px; }}
.search-field entry, .search-field entry:focus {{ all: unset; color: {TEXT}; font-size: {px(15)}px; }}
.search-field entry placeholder {{ color: {DIM}; }}
.kbd {{ background: rgba(255,255,255,0.12); border-radius: {px(9)}px; padding: {px(3)}px {px(9)}px; font-size: {px(12)}px; color: {DIM}; }}
button.cat {{ all: unset; padding: {px(8)}px {px(12)}px; border-radius: {px(11)}px; color: {TEXT}; border: 1px solid transparent; }}
button.cat label {{ font-size: {px(15)}px; font-weight: 500; }}
button.cat:hover {{ background: rgba(255,255,255,0.08); }}
button.cat.sel {{ background: linear-gradient(rgba(255,150,40,0.55), rgba(255,110,20,0.38)); border: 1px solid rgba(255,170,80,0.85);
    box-shadow: 0 0 {px(14)}px rgba(255,120,20,0.45), inset 0 1px 0 rgba(255,255,255,0.25); }}
button.cat.danger label {{ color: #ff6258; }}
button.cat.danger .glyph {{ color: #ff6258; }}
button.row {{ all: unset; padding: {px(7)}px {px(10)}px; border-radius: {px(10)}px; color: {TEXT}; }}
button.row label {{ font-size: {px(15)}px; font-weight: 500; }}
button.row:hover, button.row:focus {{ background: rgba(255,255,255,0.10); }}
.vline {{ background: rgba(255,255,255,0.12); min-width: 1px; }}
.dim {{ color: {DIM}; }}

/* ---------------------------------------------------------------- spotlight */
.spot-entry {{ font-size: {px(22)}px; }}
.spot-title {{ font-size: {px(15)}px; font-weight: 500; }}
.spot-sub {{ font-size: {px(12)}px; color: {DIM}; }}
button.spot-row {{ all: unset; padding: {px(8)}px {px(12)}px; border-radius: {px(10)}px; }}
button.spot-row:hover, button.spot-row.sel {{ background: rgba(255,138,31,0.28); }}


/* ---------------------------------------------------------------- top-bar panels (one glass popover per icon) */
.pop-title {{ font-size: {px(16)}px; font-weight: 700; }}
.pop-big {{ font-size: {px(34)}px; font-weight: 300; }}
.pop-sec {{ font-size: {px(11)}px; font-weight: 700; letter-spacing: 1px; color: {DIM}; }}
.pop-sub {{ font-size: {px(12)}px; color: {DIM}; }}
.pop-status {{ font-size: {px(13)}px; }}
.pop-status.err, .pop-sub.err {{ color: #ff8a80; }}
.pop-row-title {{ font-size: {px(14)}px; font-weight: 500; }}
.pop-sep {{ background: rgba(255,255,255,0.12); min-height: 1px; margin: {px(2)}px 0; }}
button.pop-row {{ all: unset; padding: {px(8)}px {px(10)}px; border-radius: {px(11)}px; }}
button.pop-row:hover {{ background: rgba(255,255,255,0.10); }}
button.pop-row.sel {{ background: rgba(255,138,31,0.20); }}
button.pop-row.static:hover {{ background: transparent; }}
button.pop-link {{ all: unset; padding: {px(9)}px {px(12)}px; border-radius: {px(10)}px; background: rgba(255,255,255,0.09);
    font-size: {px(13)}px; font-weight: 600; }}
button.pop-link:hover {{ background: rgba(255,255,255,0.16); }}
button.pop-mini {{ all: unset; padding: {px(5)}px {px(12)}px; border-radius: 99px; background: rgba(255,255,255,0.12);
    font-size: {px(12)}px; font-weight: 600; }}
button.pop-mini:hover {{ background: rgba(255,255,255,0.22); }}
button.pop-mini.primary {{ background: linear-gradient(#ff9a2e, #ff6a10); color: #20120a; }}
entry.pop-entry {{ background: rgba(255,255,255,0.10); border-radius: 10px; padding: {px(7)}px {px(10)}px; color: {TEXT}; min-height: 0; }}
.note-card {{ background: rgba(255,255,255,0.07); border-radius: {px(14)}px; padding: {px(10)}px {px(12)}px; }}
.bell-count {{ font-size: {px(11)}px; font-weight: 700; }}
.accent-glyph {{ color: {ACC}; }}
calendar.pop-cal {{ background: transparent; color: {TEXT}; border: none; padding: 0; }}
calendar.pop-cal > header {{ padding: {px(4)}px; }}
calendar.pop-cal > header > button {{ all: unset; padding: {px(4)}px {px(8)}px; border-radius: 8px; }}
calendar.pop-cal > header > button:hover {{ background: rgba(255,255,255,0.12); }}
calendar.pop-cal > grid > label.day-number {{ padding: {px(5)}px; border-radius: 99px; }}
calendar.pop-cal > grid > label.day-number:selected {{ background: linear-gradient(#ff9a2e, #ff6a10); color: #20120a; }}
calendar.pop-cal > grid > label.day-number.other-month {{ opacity: 0.35; }}
calendar.pop-cal > grid > label.day-name {{ color: {DIM}; font-size: {px(11)}px; }}

/* ---------------------------------------------------------------- notifications */
.notif-app {{ font-size: {px(11)}px; opacity: 0.65; }}
.notif-title {{ font-size: {px(14)}px; font-weight: 600; }}
.notif-body {{ font-size: {px(12)}px; opacity: 0.85; }}
scale.cc trough {{ background: rgba(255,255,255,0.16); border-radius: 99px; min-height: {px(8)}px; }}
scale.cc highlight {{ background: {ACC}; border-radius: 99px; }}
scale.cc slider {{ background: #fff; border-radius: 99px; min-width: {px(18)}px; min-height: {px(18)}px; box-shadow: 0 1px 4px rgba(0,0,0,0.5); }}

.toast {{ background: rgba(20,16,30,0.94); color: {TEXT}; border: 1px solid rgba(255,255,255,0.16); border-radius: 99px;
    padding: {px(10)}px {px(22)}px; font-size: {px(14)}px; font-weight: 500; box-shadow: 0 {px(8)}px {px(28)}px rgba(0,0,0,0.5); }}

/* ---------------------------------------------------------------- lock screen */
window.avyx-lock {{ background: #000; }}
.lock-scrim {{ background: rgba(10,8,18,0.42); }}
.lock-time {{ font-size: {px(104)}px; font-weight: 300; color: #fff; text-shadow: 0 {px(2)}px {px(24)}px rgba(0,0,0,0.35); }}
.lock-date {{ font-size: {px(22)}px; font-weight: 500; color: rgba(255,255,255,0.88); }}
.lock-avatar {{ min-width: {px(88)}px; min-height: {px(88)}px; border-radius: 99px; font-size: {px(38)}px; font-weight: 600; color: #20120a;
    background: linear-gradient(#ffb04a, #ff7a14); box-shadow: 0 {px(6)}px {px(22)}px rgba(0,0,0,0.45); }}
.lock-name {{ font-size: {px(19)}px; font-weight: 600; color: #fff; margin: {px(12)}px 0 {px(14)}px 0; }}
.lock-field {{ background: rgba(255,255,255,0.16); border: 1px solid rgba(255,255,255,0.28); border-radius: 99px; padding: {px(4)}px {px(6)}px {px(4)}px {px(16)}px; }}
.lock-field entry, .lock-field entry:focus {{ all: unset; color: #fff; font-size: {px(16)}px; min-height: {px(30)}px; }}
.lock-field entry placeholder {{ color: rgba(255,255,255,0.6); }}
button.lock-go {{ all: unset; min-width: {px(30)}px; min-height: {px(30)}px; border-radius: 99px; background: rgba(255,255,255,0.22); color: #fff; font-size: {px(16)}px; }}
button.lock-go:hover {{ background: rgba(255,255,255,0.36); }}
.lock-hint {{ margin-top: {px(14)}px; font-size: {px(13)}px; color: rgba(255,255,255,0.78); }}
.lock-hint.err {{ color: #ffb4a8; font-weight: 600; }}
button.lock-power {{ all: unset; padding: {px(7)}px {px(18)}px; border-radius: 99px; background: rgba(255,255,255,0.14); color: #fff; font-size: {px(13)}px; font-weight: 600; }}
button.lock-power:hover {{ background: rgba(255,255,255,0.28); }}

/* ---------------------------------------------------------------- generic app chrome */
window.avyx-app {{ background: rgb(24,19,38); color: {TEXT}; border-radius: {px(14)}px;
    box-shadow: 0 {px(18)}px {px(52)}px rgba(0,0,0,0.6), 0 0 0 1px rgba(255,255,255,0.10); }}
window.avyx-app.dialog {{ background: rgb(30,24,46); }}
window.avyx-app label {{ color: {TEXT}; }}
.app-header {{ padding: 0 {px(14)}px; min-height: {px(50)}px; background: rgba(255,255,255,0.03); border-bottom: 1px solid rgba(255,255,255,0.07);
    border-radius: {px(14)}px {px(14)}px 0 0; }}
.app-title {{ font-size: {px(15)}px; font-weight: 700; }}
windowcontrols {{ margin-right: {px(8)}px; }}
windowcontrols button {{ all: unset; min-width: {px(13)}px; min-height: {px(13)}px; border-radius: 99px; margin: 0 {px(4)}px; }}
windowcontrols button.close {{ background: #ff5f57; }}
windowcontrols button.minimize {{ background: #febc2e; }}
windowcontrols button.maximize {{ background: #28c840; }}
windowcontrols button image {{ opacity: 0; -gtk-icon-size: {px(8)}px; color: rgba(0,0,0,0.65); }}
windowcontrols:hover button image {{ opacity: 1; }}
button.tool {{ all: unset; padding: {px(6)}px {px(8)}px; border-radius: {px(8)}px; color: rgba(246,241,255,0.85); }}
button.tool:hover {{ background: rgba(255,255,255,0.10); }}
button.tool.on {{ background: rgba(255,138,31,0.30); color: #ffb067; }}
button.tool:disabled {{ opacity: 0.35; }}
button.btn {{ all: unset; padding: {px(8)}px {px(16)}px; border-radius: {px(9)}px; background: rgba(255,255,255,0.10); font-weight: 600; font-size: {px(13)}px; }}
button.btn:hover {{ background: rgba(255,255,255,0.17); }}
button.btn.primary {{ background: linear-gradient(#ff9a2e, #ff6a10); color: #1b1020; }}
button.btn.primary label {{ color: #1b1020; }}
button.btn.danger {{ background: rgba(255,80,70,0.85); }}
entry.field, .field {{ background: rgba(255,255,255,0.08); border: 1px solid rgba(255,255,255,0.14); border-radius: {px(9)}px; color: {TEXT};
    padding: {px(7)}px {px(11)}px; min-height: {px(24)}px; font-size: {px(14)}px; box-shadow: none; }}
entry.field:focus-within {{ border-color: rgba(255,138,31,0.9); }}
.dlg-title {{ font-size: {px(16)}px; font-weight: 700; }}
.dim-label {{ color: {DIM}; }}
.status-bar {{ padding: {px(6)}px {px(16)}px; color: {DIM}; font-size: {px(12)}px; border-top: 1px solid rgba(255,255,255,0.06); }}
scrollbar {{ background: transparent; }}
scrollbar slider {{ background: rgba(255,255,255,0.25); border-radius: 99px; min-width: {px(6)}px; min-height: {px(28)}px; }}
scrollbar slider:hover {{ background: rgba(255,255,255,0.4); }}
scrollbar trough {{ background: transparent; border: none; }}
switch {{ background: rgba(255,255,255,0.16); border-radius: 99px; min-width: {px(42)}px; min-height: {px(24)}px; border: none; }}
switch:checked {{ background: linear-gradient(#ff9a2e, #ff6a10); }}
switch slider {{ background: #fff; border-radius: 99px; min-width: {px(20)}px; min-height: {px(20)}px; margin: {px(2)}px; box-shadow: 0 1px 3px rgba(0,0,0,0.5); border: none; }}

/* ---------------------------------------------------------------- files */
.files-side {{ background: rgba(255,255,255,0.035); border-right: 1px solid rgba(255,255,255,0.06); padding: {px(12)}px {px(10)}px; }}
.side-head {{ font-size: {px(11)}px; font-weight: 700; letter-spacing: {px(1)}px; color: {DIM}; margin: {px(10)}px {px(10)}px {px(4)}px; }}
button.side {{ all: unset; padding: {px(8)}px {px(12)}px; border-radius: {px(9)}px; color: {TEXT}; }}
button.side label {{ font-size: {px(14)}px; font-weight: 500; }}
button.side:hover {{ background: rgba(255,255,255,0.08); }}
button.side.sel {{ background: linear-gradient(rgba(255,150,40,0.55), rgba(255,110,20,0.38)); box-shadow: inset 0 1px 0 rgba(255,255,255,0.22); }}
flowbox.items {{ padding: {px(14)}px; }}
flowboxchild {{ border-radius: {px(12)}px; padding: {px(8)}px {px(4)}px; }}
flowboxchild:hover {{ background: rgba(255,255,255,0.06); }}
flowboxchild:selected {{ background: rgba(255,138,31,0.30); }}
flowboxchild label {{ font-size: {px(13)}px; font-weight: 500; }}
list.items {{ background: transparent; }}
list.items row {{ padding: {px(6)}px {px(14)}px; border-radius: {px(8)}px; margin: 0 {px(8)}px; background: transparent; }}
list.items row:hover {{ background: rgba(255,255,255,0.06); }}
list.items row:selected {{ background: rgba(255,138,31,0.30); }}
.empty-note {{ font-size: {px(15)}px; color: {DIM}; }}
.sel-frame {{ }}

/* ---------------------------------------------------------------- settings */
.set-side {{ background: rgba(255,255,255,0.035); border-right: 1px solid rgba(255,255,255,0.06); padding: {px(12)}px {px(10)}px; }}
.set-title {{ font-size: {px(24)}px; font-weight: 700; margin-bottom: {px(8)}px; }}
.set-group {{ background: rgba(255,255,255,0.06); border-radius: {px(12)}px; }}
.set-row {{ padding: {px(12)}px {px(16)}px; min-height: {px(26)}px; }}
.set-row + .set-row {{ border-top: 1px solid rgba(255,255,255,0.07); }}
.set-row .sub {{ font-size: {px(12)}px; color: {DIM}; }}
.mono {{ font-family: "DejaVu Sans Mono", "Noto Sans Mono", monospace; }}

/* ---------------------------------------------------------------- installer */
.inst-title {{ font-size: {px(30)}px; font-weight: 700; }}
.inst-text {{ font-size: {px(15)}px; color: rgba(246,241,255,0.82); }}
.inst-note {{ font-size: {px(12)}px; color: {DIM}; }}
.inst-warn {{ color: #ff8f84; font-size: {px(13)}px; margin-top: {px(10)}px; min-height: {px(18)}px; }}
.inst-foot {{ padding: {px(14)}px {px(22)}px; border-top: 1px solid rgba(255,255,255,0.07); }}
progressbar.inst trough {{ background: rgba(255,255,255,0.12); border-radius: 99px; min-height: {px(10)}px; border: none; }}
progressbar.inst progress {{ background: linear-gradient(90deg, #ff9a2e, #ff6a10); border-radius: 99px; min-height: {px(10)}px; min-width: 0; margin: 0; border: none; }}
check, radio {{ background: rgba(255,255,255,0.10); border: 1px solid rgba(255,255,255,0.35); min-width: {px(18)}px; min-height: {px(18)}px; box-shadow: none; -gtk-icon-source: none; }}
radio {{ border-radius: 99px; }}
check {{ border-radius: {px(5)}px; }}
check:checked, radio:checked {{ background: linear-gradient(#ff9a2e, #ff6a10); border-color: #ff9a2e; color: #1b1020; }}

/* ---------------------------------------------------------------- calculator */
window.calc {{ background: rgb(20,16,32); }}
.calc-display {{ font-size: {px(46)}px; font-weight: 300; padding: {px(8)}px {px(18)}px {px(14)}px; }}
.calc-expr {{ font-size: {px(14)}px; color: {DIM}; padding: 0 {px(20)}px; }}
button.key {{ all: unset; background: rgba(255,255,255,0.10); border-radius: {px(14)}px; font-size: {px(20)}px; font-weight: 500;
    min-height: {px(58)}px; }}
button.key label {{ color: {TEXT}; }}
button.key:hover {{ background: rgba(255,255,255,0.17); }}
button.key:active {{ background: rgba(255,255,255,0.26); }}
button.key.fn {{ background: rgba(255,255,255,0.18); }}
button.key.op {{ background: linear-gradient(#ff9a2e, #ff6a10); }}
button.key.op label {{ color: #1b1020; font-weight: 700; }}

/* ---------------------------------------------------------------- editor / photos */
textview.editor {{ background: transparent; color: {TEXT}; font-family: "DejaVu Sans Mono", "Noto Sans Mono", monospace; font-size: {px(14)}px; }}
textview.editor text {{ background: transparent; color: {TEXT}; }}
.photo-bg {{ background: #0c0914; }}
"""


_provider = None

ICON_THEME = "AVYX-Aura"


def apply_icon_theme():
    """Select the AVYX Aura icon theme (installed in /usr/share/icons; AVYX_ICON_PATH adds a search folder for development)."""
    display = Gdk.Display.get_default()
    if display is None:
        return
    it = Gtk.IconTheme.get_for_display(display)
    extra = os.environ.get("AVYX_ICON_PATH")
    if extra:
        it.add_search_path(extra)
    try:
        Gtk.Settings.get_default().set_property("gtk-icon-theme-name", ICON_THEME)
    except Exception:
        pass


def apply():
    global _provider
    _provider = Gtk.CssProvider()
    _provider.load_from_string(build_css())
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), _provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)
    # make sure GTK itself uses a dark theme (affects scrollbars, entries ...)
    s = Gtk.Settings.get_default()
    try:
        s.set_property("gtk-application-prefer-dark-theme", True)
    except Exception:
        pass
