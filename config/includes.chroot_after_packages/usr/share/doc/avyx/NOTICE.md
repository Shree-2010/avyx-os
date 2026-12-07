# AVYX OS: licences and provenance

AVYX OS is a Debian 13 system with a desktop written in Rust. This file says where each part comes from.

| Part | Origin | Licence |
|---|---|---|
| AVYX programs (shell, session, settings, installer, apps, tools) | Written for this project in Rust, source: https://github.com/Shree-2010/avyx-os | MIT (`LICENSE` in this folder) |
| AVYX Aura icon theme (76 icons) | Supplied by the project owner; see `NOTICE-AURA.txt` for the changes made on import | Supplied by the project owner; no separate licence text came with the pack |
| Default wallpaper "Golden Hour" | Drawn by code (`tools/gen_wallpaper.py` in the repository); no photograph or third-party artwork | MIT |
| Boot logo and wordmark | Supplied by the project owner | Supplied by the project owner |
| Papirus icon pack (optional second pack in Settings, not the default) | Debian package `papirus-icon-theme` | GPL-3.0 |
| Inter font | Debian package `fonts-inter` | SIL Open Font License 1.1 |
| Brave browser | Brave's official apt repository, installed unmodified at build time | Mostly MPL-2.0 with other licences; "Brave" is a trademark of Brave Software, Inc. |
| AVYX compositor (`/opt/avyx/compositor/bin/labwc`) | labwc fork https://github.com/singularityos-lab/labwc at revision `56dbcff215f2af31afb9331e9523e2e2959dbcaa` (wlroots 0.20, SceneFX, libsfdo and pixman built in statically), built unmodified in the image build; exact revisions of everything bundled are in `/usr/share/doc/avyx-compositor/SOURCE.txt` | labwc GPL-2.0-only; wlroots, SceneFX, pixman, libxkbcommon, wayland MIT; libsfdo BSD-2-Clause (licence files in `/usr/share/doc/avyx-compositor/`) |
| AVYX Glass refraction shader (`/usr/share/avyx/labwc/avyx-liquid.frag`) | Written for this project; loaded by the compositor at run time | MIT |
| Glass protocol description used by the shell (`singularity-blur-unstable-v1.xml`) | Copied from the compositor fork above | Copyright Singularity Desktop; see the file header |
| Linux kernel, labwc (Debian package), GTK, systemd and all other system software | Debian 13 packages | Each package's own licence in `/usr/share/doc/<package>/copyright` |

AVYX OS contains no Apple, Microsoft, Google or ASUS logos, icons, wallpapers, fonts or sounds. Names such as "AVYX Glass" and "AVYX Pill" are AVYX's own.

See `SOURCE-OFFER.md` for how to get the source code of the GPL-licensed software.
