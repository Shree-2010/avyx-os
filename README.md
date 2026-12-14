# AVYX OS — BUILD BEYOND LIMITS

A lightweight desktop operating system for old laptops: Debian 13 base, Wayland (labwc), and a desktop written entirely in Rust (GTK4).

- `rust/` — all AVYX programs: `avyx-shell` (top bar, dock, launcher, lock screen, panels), `avyx-session`, `avyx-wm`, `avyx-settings`, `avyx-installer` / `avyx-install`, Files, Photos, Media, Editor, Calculator, System Monitor, Screenshot, `avyx-ctl`, `avyx-audit`, `avyx-update`
- `tools/build-compositor.sh` and `tools/glass_lab/` — the AVYX Glass compositor (pinned labwc fork) and the headless lab that tests its refraction material in CI
- `config/` — live-build configuration (package lists, hooks, files copied into the image)
- Programs from other systems: Wine (Windows), Flatpak/Flathub and AppImage (Linux), Waydroid (Android, from trixie-backports), set up by `config/hooks/live/0055-avyx-compat.hook.chroot` and used from the **Store** (`rust/crates/avyx-apps/src/compat.rs`). macOS programs cannot run on Linux and are not supported.
- Security tools: `avyx-firewall` (nftables host firewall, rules rendered from `/etc/avyx/firewall.conf`, Settings → Firewall), `avyx-vault` (LUKS2 vaults in `~/Vaults` and unlocking of BitLocker drives from Windows, Settings → Encryption) and VeraCrypt from the project's signed release (`config/hooks/live/0056-avyx-veracrypt.hook.chroot`). BitLocker volumes can be unlocked, not created, on Linux.
- Desktop: the dock hides automatically (switch in Settings → Dock & Menu Bar; `AVYX_NO_AUTOHIDE=1` turns it off; the top bar always stays), the top bar shows the menus of the application in front, a "Search or Ask" capsule (the AVYX Pill) sits under it (click it to search applications, work out a sum, run a `>` command or search the web; the microphone button switches the microphone on or off, there is no voice assistant; see `docs/AVYX-GLASS-DESIGN.md`), and the desktop has an analogue clock, a calendar and a battery widget. Windows, sidebars, cards and menus are translucent AVYX Glass surfaces and windows, menus, the launcher and notifications fade in and out. The MacTahoe icon pack by vinceliuice (GPL-3.0) is not in the image (it contains Apple's logo and recreations of Apple's application icons); Settings has a button that downloads it from its author's repository (one pinned commit) when you want it.
- Image size: the squashfs uses zstd level 19 with 1 MiB blocks (`tools/ci-build.sh`); the build leaves out man pages, translations other than English and Brave's other languages (`config/includes.chroot_before_packages/etc/dpkg/dpkg.cfg.d/01-avyx-slim`, removed again at the end of the build), removes firmware for hardware old Intel laptops do not have (AMD Radeon GPUs, MediaTek and Wi-Fi 6/7 chips, server network cards; `config/hooks/live/0015-avyx-trim-firmware.hook.chroot`), strips the debug information from Wine's Windows-format DLLs (`0057-avyx-wine-strip.hook.chroot`), keeps no apt indices or caches and has no Vulkan drivers; every build writes `package-sizes.txt` and `folder-sizes.txt` to the `ci-debian` branch to show where the space goes
- `data/` — icon theme (AVYX Aura), wallpaper, branding
- `tools/` — build script (`ci-build.sh`) and asset generators (developer tools only, never shipped)
- `.github/workflows/` — CI: builds the ISO in a Debian 13 container, boots it in QEMU (UEFI and BIOS), installs it to a blank disk, boots the installed disk, and writes release notes from the measured results

The `yocto` branch holds an earlier Yocto-based attempt; the product is the Debian + Rust build on the `debian` branch.

Test results, screenshots and logs of every build are on the `ci-debian` branch. The release notes list what was measured and what was **not** verified (for example real hardware and Secure Boot).

Licences: AVYX code is MIT. Everything else keeps its own licence; see `config/includes.chroot_after_packages/usr/share/doc/avyx/NOTICE.md`.
