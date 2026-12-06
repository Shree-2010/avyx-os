# AVYX OS 0.1.0-dev.18 (CI pre-release)

**This is a development build for testing, not a finished release.** It was built from commit `6f636a5fc0` by [CI run](https://github.com/Shree-2010/avyx-os/actions/runs/46632178676).

| File | Size | SHA-256 |
|---|---|---|
| `AVYX-OS-0.1.0-dev.18-x86_64.iso` | 896 MiB | `27e2344c005abfd79133b104e5a4ebaaf10b241cc73d63bddd0449e6b6751eb1` |

Write it to a USB stick (for example with `dd`, balenaEtcher or Ventoy) and boot it: it works on UEFI and legacy BIOS PCs.
Live login is automatic; the live user is `avyx` and has no password.

## What CI measured (QEMU/KVM virtual machine: 2 vCPU Sandy Bridge, 4 GB RAM, plain VGA, no 3D)

| Test | UEFI | Legacy BIOS |
|---|---|---|
| Live ISO boots to the AVYX desktop | PASS | PASS |
| Desktop ready (seconds after power-on, VM clock) | 10.1 s | 10.1 s |
| RAM used at idle desktop | 201 MB | 204 MB |
| Brave starts and loads a page (headless) | **FAIL** | **FAIL** |
| Lock-screen password check accepts the right password and rejects a wrong one (throw-away test account) | PASS | PASS |
| Installer backend installs to a blank 10 GB disk | PASS | PASS |
| Installed system boots to the desktop on its own | PASS | PASS |
| RAM used at idle (installed system) | 196 MB | 204 MB |

Screenshots, serial logs and package lists: [`ci-yocto` branch](https://github.com/Shree-2010/avyx-os/tree/ci-yocto).
A result of PASS means the desktop shell reported itself ready and the screenshots show it; it does not mean every feature works.

## How this ISO was built
- Built with the **Yocto Project** (poky `scarthgap`, BitBake, distro `avyx`, image `avyx-image`, `image-live` ISO). Every package is compiled from source by BitBake recipes in `meta-avyx` plus `poky`, `meta-openembedded` and `meta-wayland`; the one exception is Brave, which is the official Brave release repackaged by a recipe.
- BitBake needs some Linux machine to run on; here that is a GitHub-hosted Ubuntu 24.04 runner. It is only the workshop: nothing from it is copied into the ISO.
- The root file system holds **1388 packages, 1388 of them with a Yocto recipe revision (`-rN`)**; the full list is the release file `AVYX-OS-0.1.0-dev.18-x86_64.packages.txt`.
- Ubuntu/Debian packages or package managers (dpkg, apt, rpm, opkg) found in that list: **0**.

## Not verified (read this)
- **No real hardware has been tested**, including old Intel i3 laptops. Virtual-machine timings are not representative.
- Wi-Fi, Bluetooth, sound, battery, brightness, touchpad and GPU acceleration are untested; drivers and firmware are included but unproven.
- The installer **erases the whole disk you choose**. No dual-boot, partition resizing, encryption or Secure Boot. In CI the installer backend is driven unattended; the graphical installer pages are only checked as screenshots with sample data.

## Known limitations
- Window overview and a login screen are not built yet (the desktop logs in automatically). The lock screen is a full-screen overlay, not a compositor session lock: it keeps casual users out but is not a security boundary.
- The boot menus (BIOS and UEFI) and the splash use your logo; they are checked only through QEMU screenshots, not on real screens.
- Brave (Brave Browser 158.1.100.59 unknown) is the unmodified official release; CI only checks that it starts and loads a page headless. Video/DRM playback, sync, extensions and GPU acceleration are untested, and it needs about 1 GB of RAM to be comfortable.
- Media player: mpv 0.35.1 Copyright © 2000-2023 mpv/MPlayer/mplayer2 projects is installed and starts; playback of real media files is untested.
- The AVYX Store, Wine and Waydroid are not in this image yet.
- English only. The weather widget needs internet and a location set in Settings.
