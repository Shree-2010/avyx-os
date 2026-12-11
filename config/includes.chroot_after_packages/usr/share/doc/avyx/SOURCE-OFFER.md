# Source code offer

Much of this system is free software under the GNU General Public License and similar licences that give you the right to the source code.

- **AVYX programs:** https://github.com/Shree-2010/avyx-os (the commit is printed in the release notes of every ISO).
- **Debian packages:** the exact source of every package on this ISO is published by Debian. The package list with versions is `packages.txt` in the release. Get a package's source with `apt source <package>` after enabling a `deb-src` line for Debian 13, or from https://snapshot.debian.org/ for the exact version.
- **AVYX compositor (labwc fork, GPL-2.0):** https://github.com/singularityos-lab/labwc at commit `56dbcff215f2af31afb9331e9523e2e2959dbcaa`. It is built from that commit with one small AVYX patch to the bundled SceneFX (`tools/compositor-patches/scenefx-avyx-clear-glass.patch`); the bundled libraries and their exact revisions are listed in `/usr/share/doc/avyx-compositor/SOURCE.txt`, and the build recipe is `tools/build-compositor.sh` in the AVYX repository.
- **VeraCrypt** (project package, not from Debian): source at https://github.com/veracrypt/VeraCrypt (tag `VeraCrypt_1.26.31`); on request in writing we also supply the source, as the GPL/LGPL packages above.
- **Waydroid** (from Debian trixie-backports) and **Wine**/**Flatpak** (Debian 13): `apt source <package>` as above; upstream https://github.com/waydroid/waydroid, https://www.winehq.org/, https://github.com/flatpak/flatpak
- **Brave:** https://github.com/brave/brave-browser
- **On request:** if you cannot get a source package from the places above, open an issue at https://github.com/Shree-2010/avyx-os/issues naming the package and the ISO version (the file `/etc/avyx-version`) and we will provide it. This offer is valid for three years after the date of each release.
