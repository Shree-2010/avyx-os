# AVYX OS ISO

This branch holds the ISO file itself (stored with Git LFS, because it is larger than GitHub's 100 MB limit for normal files).
The source code is on the `yocto` branch.

| File | Size | SHA-256 |
|---|---|---|
| `AVYX-OS-0.1.0-dev.17-x86_64.iso` | 896 MiB (939,524,096 bytes) | `f065431ffa8b0d13f2a7892e9f0c1c51cb6263ab49283c7c75ad5b346322cdb5` |

Download: https://github.com/Shree-2010/avyx-os/raw/iso/AVYX-OS-0.1.0-dev.17-x86_64.iso
Check it with `sha256sum -c AVYX-OS-0.1.0-dev.17-x86_64.iso.sha256`.

This is the same file as the pre-release `yocto-latest` (CI build, testing only), built with the Yocto Project (poky scarthgap, distro `avyx`, `image-live`).
It is **version 0.1.0-dev.17**. It does not contain the later 27A1 version name, the security hardening or the AVYX Aura icon theme: those are not built yet.

## Known limitations (measured by CI in a virtual machine; nothing here was tested on real hardware)
- No real hardware tested, including old Intel i3 laptops; Wi-Fi, Bluetooth, sound, battery, brightness, touchpad and GPU acceleration are untested.
- Brave starts-and-loads-a-page test FAILED in CI (headless); treat the browser as unverified.
- The installer erases the whole disk you choose; no dual-boot, encryption or Secure Boot.
- The lock screen is an overlay, not a security boundary; no login screen yet (live session logs in automatically as `avyx`, no password).
- The AVYX Store, Wine and Waydroid are not in this image; English only.
- Full CI results: https://github.com/Shree-2010/avyx-os/releases/tag/yocto-latest
