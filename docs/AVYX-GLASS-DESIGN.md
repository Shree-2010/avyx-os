# AVYX Glass: how the AVYX OS desktop is laid out

AVYX OS follows the layout and interaction conventions of a modern desktop (menu bar on top, a dock, a search
capsule, sidebar windows, translucent system surfaces). It does **not** use anyone's wallpaper, icons, fonts, sounds
or names: the material is called AVYX Glass, the capsule under the menu bar is the AVYX Pill, and every asset is
original or under a free licence listed in `NOTICE.md`.

Design rules (they follow the "restrained glass" contract of the macOS design guide the project was pointed to):

1. **The window is the outer container.** Application windows have no rounded shell or card inside them. Sidebars,
   content, inspectors and forms are panes separated by hairlines.
2. **Start with zero cards.** Settings groups are grouped forms (one rounded section per group with hairlines between
   rows), the way a macOS settings window is built; nothing else gets a box.
3. **Glass belongs to system chrome**: the menu bar, the Dock, the AVYX Pill, the launcher, the panels and menus of the
   menu bar, notifications. Rows, list items and form controls are not glass.
4. **No competing borders and shadows.** Selection is one translucent fill; list rows have no shadow.

## Appearance

Settings > Wallpaper & Appearance offers Light, Dark and Automatic (the default; light from 07:00 to 19:00 by the
computer's clock). Every program follows a change within about two seconds. The light appearance comes with the
original "Daylight" wallpaper (`tools/gen_wallpaper_day.py`), the dark one with the dusk scene. The accent colour is
blue, the calendar's "today" is red, switches and sliders are flat with a round white knob.

## Pane map

| Surface | Panes |
|---|---|
| Settings | sidebar pane / page pane (title, flat sections of rows) |
| Files | sidebar pane / content pane (icon grid or list) |
| Store | search field / content pane |
| Launcher | one glass sheet: search field, answer line, application grid |

## Glass map

| Glass | Not glass |
|---|---|
| menu bar, Dock, AVYX Pill, launcher sheet, menu bar panels and menus, notification cards, toast, Run box | Settings rows and sections, Files and Store content, list rows, buttons inside windows |

## Search or Ask (the AVYX Pill)

* At rest the Pill sits under the menu bar at the top centre. Click it, or press Super, to open the launcher.
* The launcher searches applications, works out a sum typed into the field (`12*(3+4)`, `sqrt(2)`, `2^10`; Return
  copies the result), runs a command that starts with `>` and, when no application matches, offers a web search
  (DuckDuckGo in the default browser).
* The microphone button on the Pill switches the default microphone on or off. **There is no voice assistant and no AI.**
* Settings > Dock & Menu Bar > "Show Search or Ask under the menu bar" turns the capsule off.
* Volume, brightness and microphone changes show on the capsule for 1.5 s.

## States and accessibility

* Dock: fades out when unused (Settings), the menu bar never hides.
* The glass material is drawn by the AVYX compositor on real GPUs; on a plain software renderer the same surfaces are
  drawn as translucent panels without refraction (see README "Known limitations").
* Text is white on dark translucent surfaces; the UI scale in Settings enlarges all of it.
* Not verified: keyboard-only use of every pane, screen readers, high-contrast mode.
