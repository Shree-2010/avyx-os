# AVYX OS: licences and provenance

AVYX OS is a Debian 13 system with a desktop written in Rust. This file says where each part comes from.

| Part | Origin | Licence |
|---|---|---|
| AVYX programs (shell, session, settings, installer, apps, tools) | Written for this project in Rust, source: https://github.com/Shree-2010/avyx-os | MIT (`LICENSE` in this folder) |
| AVYX Aura icon theme (76 icons) | Supplied by the project owner; see `NOTICE-AURA.txt` for the changes made on import | Supplied by the project owner; no separate licence text came with the pack |
| Default wallpaper "Golden Hour" | Drawn by code (`tools/gen_wallpaper.py` in the repository); no photograph or third-party artwork | MIT |
| Boot logo and wordmark | Supplied by the project owner | Supplied by the project owner |
| Papirus icon pack (not in the image; installed from the AVYX Store on request) | Debian package `papirus-icon-theme` | GPL-3.0 |
| Inter font | Debian package `fonts-inter` | SIL Open Font License 1.1 |
| Brave browser | Brave's official apt repository, installed unmodified at build time | Mostly MPL-2.0 with other licences; "Brave" is a trademark of Brave Software, Inc. |
| AVYX compositor (`/opt/avyx/compositor/bin/labwc`) | labwc fork https://github.com/singularityos-lab/labwc at revision `56dbcff215f2af31afb9331e9523e2e2959dbcaa` (wlroots 0.20, SceneFX, libsfdo and pixman built in statically), built in the image build with one AVYX patch to the bundled SceneFX (`tools/compositor-patches/scenefx-avyx-clear-glass.patch` in the AVYX repository; it makes the glass material skip blurring); exact revisions of everything bundled are in `/usr/share/doc/avyx-compositor/SOURCE.txt` | labwc GPL-2.0-only; wlroots, SceneFX, pixman, libxkbcommon, wayland MIT; libsfdo BSD-2-Clause (licence files in `/usr/share/doc/avyx-compositor/`) |
| AVYX Glass refraction shader (`/usr/share/avyx/labwc/avyx-liquid.frag`) | Written for this project; loaded by the compositor at run time | MIT |
| Glass protocol description used by the shell (`singularity-blur-unstable-v1.xml`) | Copied from the compositor fork above | Copyright Singularity Desktop; see the file header |
| Wine (Windows programs), `fonts-wine`, `winetricks`, `cabextract` | Debian packages (`wine`, `wine64`, `libwine`, 32-bit part `wine32:i386`) | LGPL-2.1-or-later (Wine); winetricks LGPL-2.1; each package's `copyright` file. "Windows" and "Microsoft" are trademarks of Microsoft; Wine is not made or endorsed by Microsoft and no Microsoft software is included |
| Flatpak and the Flathub repository file | Debian package `flatpak`; `/etc/flatpak/remotes.d/flathub.flatpakrepo` fetched at build time from dl.flathub.org (a signed repository description; no application is included) | Flatpak LGPL-2.1-or-later; programs installed from Flathub keep their own licences |
| Waydroid (Android container tool) and its dependencies (LXC, Python 3 and libraries) | Debian `trixie-backports` (Debian 13 itself does not have it). **The Android system image is not included**; Waydroid downloads it only when the user sets Android up | Waydroid GPL-3.0; the Android system it downloads (LineageOS-based) has its own licences; "Android" is a trademark of Google LLC and no Google software is included. This is the only reason Python is in the image: AVYX's own programs are Rust |
| VeraCrypt (encrypted volumes) | The project's own Debian 13 package, version 1.26.31, downloaded at build time from https://github.com/veracrypt/VeraCrypt/releases and checked against the signature made with the VeraCrypt key (fingerprint 5069A233D55A0EEB174A5FC3821ACD02680D16DE, as published on veracrypt.io). If the check fails the image is built without it (`/usr/share/doc/avyx/VERACRYPT-BUILD.txt`) | VeraCrypt licence (Apache-2.0 for the VeraCrypt code, TrueCrypt License 3.0 for the code derived from TrueCrypt); see `/usr/share/doc/veracrypt/`. It is free software but not under a Debian-free licence, which is why it is not a Debian package |
| cryptsetup, e2fsprogs, nftables, `ntfs-3g` | Debian packages (used by the vaults, the BitLocker unlock and the firewall) | GPL-2.0-or-later / LGPL-2.1-or-later; each package's `copyright` file. BitLocker is a trademark of Microsoft; AVYX OS only unlocks drives with the open `cryptsetup` BITLK support and includes no Microsoft software |
| Linux kernel, labwc (Debian package), GTK, systemd and all other system software | Debian 13 packages | Each package's own licence in `/usr/share/doc/<package>/copyright` |

macOS programs cannot run on Linux; AVYX OS does not include or download any Apple software or Mac emulation.

AVYX OS contains no Apple, Microsoft, Google or ASUS logos, icons, wallpapers, fonts or sounds. Names such as "AVYX Glass" and "AVYX Pill" are AVYX's own.

See `SOURCE-OFFER.md` for how to get the source code of the GPL-licensed software.
