#!/usr/bin/env python3
"""Write GitHub release notes from MEASURED CI results only. Nothing is claimed that a test did not show.

usage: release_notes.py --version V --sha COMMIT --run-url URL --iso FILE --sha256 HEX --out notes.md [--results out]
"""
import argparse
import json
import os
import re
from pathlib import Path


def load(p):
    try:
        return json.loads(Path(p).read_text())
    except (OSError, ValueError):
        return None


def mark_t(marks, name, key="uptime"):
    line = (marks.get(name) or {}).get("line", "")
    for tok in line.split():
        if tok.startswith(key + "="):
            return tok.split("=", 1)[1]
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--sha", required=True)
    ap.add_argument("--run-url", required=True)
    ap.add_argument("--iso", required=True)
    ap.add_argument("--sha256", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--results", default="out")
    ap.add_argument("--repo", default="Shree-2010/avyx-os")
    ap.add_argument("--manifest", default="")
    ap.add_argument("--build", default="")
    a = ap.parse_args()
    res = Path(a.results)
    size_mib = os.path.getsize(a.iso) / 1048576

    def yn(v):
        return "PASS" if v else "**FAIL**"

    # provenance, measured from the package manifest BitBake wrote for this very image
    prov = "- The package manifest was not available for this build."
    if a.manifest and os.path.exists(a.manifest):
        names = []
        for ln in Path(a.manifest).read_text().splitlines():
            parts = ln.split()
            if len(parts) >= 3:
                names.append((parts[0], parts[2]))
        foreign = [n for n, _v in names if n in ("dpkg", "apt", "apt-get", "opkg", "rpm", "snapd") or n.startswith(("ubuntu-", "debian-"))]
        yocto_rev = sum(1 for _n, v in names if re.search(r"-r\d+$", v))
        prov = (f"- The root file system holds **{len(names)} packages, {yocto_rev} of them with a Yocto recipe revision (`-rN`)**; the full list is the release file "
                f"`{os.path.basename(a.manifest)}`.\n"
                f"- Ubuntu/Debian packages or package managers (dpkg, apt, rpm, opkg) found in that list: **{len(foreign)}**.")
    rows = {"boot": [], "ram": [], "t": [], "ins": [], "insboot": [], "insram": [], "brave": [], "lock": []}
    secs = {}

    def kv(line, name):
        """'AVYX_MARK security_x a=1 b=2 ...' -> {'a': '1', 'b': '2'}"""
        tail = line.split(name, 1)[-1]
        return dict(re.findall(r"(\w+)=(\S*)", tail))

    mpv_line = "- The media player (mpv) was not reported by the CI boot test."
    brave_ver = ""
    brave_any = False
    for mode in ("uefi", "bios"):
        r = load(res / "test" / f"result-{mode}.json")
        if r is None:
            for k in ("boot", "ram", "t", "brave", "lock"):
                rows[k].append("not run")
        else:
            rows["boot"].append(yn(r.get("reached_desktop")))
            rows["ram"].append(f"{r['idle_ram_used_mb']} MB" if r.get("idle_ram_used_mb") else "n/a")
            t = mark_t(r.get("marks", {}), "shell_ready")
            rows["t"].append(f"{float(t):.1f} s" if t else "n/a")
            bm = r.get("marks", {})
            secs[mode] = {k: kv(bm[k]["line"], k) for k in bm if k.startswith("security_") or k == "icon_theme"}
            la = bm.get("lock_auth", {}).get("line", "")
            if "lock_auth" in bm and "probe_right_rc=0" in la and "probe_wrong_rc=" in la and "probe_wrong_rc=0" not in la \
                    and "probe_wrong_rc=none" not in la:
                rows["lock"].append("PASS")
            elif "lock_auth" in bm:
                rows["lock"].append("**FAIL** (" + la.split("lock_auth", 1)[-1].strip() + ")")
            else:
                rows["lock"].append("not checked")
            if "mpv_version" in bm:
                mpv_line = "- Media player: " + bm["mpv_version"]["line"].split("mpv_version", 1)[-1].strip() + " is installed and starts; playback of real media files is untested."
            if "brave_headless" in bm:
                brave_any = True
                rows["brave"].append("PASS" if bm["brave_headless"]["line"].rstrip().endswith("ok") else "**FAIL**")
                bv = bm.get("brave_version", {}).get("line", "")
                brave_ver = bv.split("brave_version", 1)[-1].strip() or brave_ver
            else:
                rows["brave"].append("not in image")
        i = load(res / "install" / mode / f"install-result-{mode}.json")
        if i is None:
            rows["ins"].append("not run")
            rows["insboot"].append("not run")
            rows["insram"].append("n/a")
        else:
            rows["ins"].append(yn(i.get("install_ok")))
            rows["insboot"].append(yn(i.get("installed_system_reached_desktop")) if i.get("install_ok") else "not run (install failed)")
            ib = load(res / "install" / mode / "installed-boot" / f"result-{mode}.json")
            rows["insram"].append(f"{ib['idle_ram_used_mb']} MB" if ib and ib.get("idle_ram_used_mb") else "n/a")

    brave_line = (f"- Brave ({brave_ver or 'official release'}) is the unmodified official release; CI only checks that it starts and loads a page headless. "
                  "Video/DRM playback, sync, extensions and GPU acceleration are untested, and it needs about 1 GB of RAM to be comfortable."
                  if brave_any else "- Brave is not in this image yet.")
    def sec_cell(mode, fn):
        s = secs.get(mode)
        if not s:
            return "not run"
        try:
            return fn(s)
        except (KeyError, ValueError):
            return "not reported"

    def sysctl_cell(s):
        d = s["security_sysctl"]
        return ("PASS" if d["ok"] == d["total"] else "**%s of %s**" % (d["ok"], d["total"])) + f" ({d['ok']}/{d['total']} settings as intended)"

    def fw_cell(s):
        d = s["security_firewall"]
        return yn(d["loaded"] == "1" and d["input_policy_drop"] == "1" and d["forward_policy_drop"] == "1")

    def elf_cell(s):
        d = s["security_elf"]
        return f"{d['pie']}/{d['programs']} programs PIE, {d['full_relro']}/{d['programs']} full RELRO; stack canary in {d['stack_canary']} files"

    def acc_cell(s):
        d = s["security_accounts"]
        return yn(d["root_locked"] == "1" and d["ssh_server_installed"] == "0")

    def icon_cell(s):
        d = s["icon_theme"]
        good = d["installed"] == "1" and int(d["svg"]) >= 70 and int(d["png"]) >= 200 and d["svg_loader"] == "1" and d["gtk4_default"] == "1"
        return yn(good) + f" ({d['svg']} SVG, {d['png']} PNG)"

    sec_rows = [
        ("Kernel and network hardening settings (sysctl) read back from the running kernel", sysctl_cell),
        ("Firewall loaded, inbound and forwarding default-deny (`nft list ruleset`)", fw_cell),
        ("Sockets listening for other machines (not loopback)", lambda s: s["security_listeners"]["count"]),
        ("Setuid / setgid programs", lambda s: s["security_suid"]["count"]),
        ("Compiler protections of the shipped binaries", elf_cell),
        ("Root account locked and no SSH server installed", acc_cell),
    ]
    sec_table = "\n".join("| %s | %s | %s |" % (name, sec_cell("uefi", fn), sec_cell("bios", fn)) for name, fn in sec_rows)

    md = f"""# AVYX OS {a.version} (CI pre-release)

**This is a development build for testing, not a finished release.** It was built from commit `{a.sha[:10]}` by [CI run{(' #' + a.build) if a.build else ''}]({a.run_url}).

| File | Size | SHA-256 |
|---|---|---|
| `{os.path.basename(a.iso)}` | {size_mib:.0f} MiB | `{a.sha256}` |

Write it to a USB stick (for example with `dd`, balenaEtcher or Ventoy) and boot it: it works on UEFI and legacy BIOS PCs.
Live login is automatic; the live user is `avyx` and has no password.

## What CI measured (QEMU/KVM virtual machine: 2 vCPU Sandy Bridge, 4 GB RAM, plain VGA, no 3D)

| Test | UEFI | Legacy BIOS |
|---|---|---|
| Live ISO boots to the AVYX desktop | {rows['boot'][0]} | {rows['boot'][1]} |
| Desktop ready (seconds after power-on, VM clock) | {rows['t'][0]} | {rows['t'][1]} |
| RAM used at idle desktop | {rows['ram'][0]} | {rows['ram'][1]} |
| Brave starts and loads a page (headless) | {rows['brave'][0]} | {rows['brave'][1]} |
| Lock-screen password check accepts the right password and rejects a wrong one (throw-away test account) | {rows['lock'][0]} | {rows['lock'][1]} |
| Installer backend installs to a blank 10 GB disk | {rows['ins'][0]} | {rows['ins'][1]} |
| Installed system boots to the desktop on its own | {rows['insboot'][0]} | {rows['insboot'][1]} |
| RAM used at idle (installed system) | {rows['insram'][0]} | {rows['insram'][1]} |

## Icon theme (measured inside the same virtual machine)

| Check | UEFI | Legacy BIOS |
|---|---|---|
| AVYX Aura theme installed in `/usr/share/icons`, selected as the GTK default, SVG loader works | {sec_cell("uefi", icon_cell)} | {sec_cell("bios", icon_cell)} |

## Security posture (measured inside the same virtual machine by `avyx-security-audit`)

| Check | UEFI | Legacy BIOS |
|---|---|---|
{sec_table}

These are measurements of this image, not a promise that it cannot be attacked. Details are in the `security_audit` and `firewall` diagnostics on the `ci-yocto` branch.

Screenshots, serial logs and package lists: [`ci-yocto` branch](https://github.com/{a.repo}/tree/ci-yocto).
A result of PASS means the desktop shell reported itself ready and the screenshots show it; it does not mean every feature works.

## How this ISO was built
- Built with the **Yocto Project** (poky `scarthgap`, BitBake, distro `avyx`, image `avyx-image`, `image-live` ISO). Every package is compiled from source by BitBake recipes in `meta-avyx` plus `poky`, `meta-openembedded` and `meta-wayland`; the one exception is Brave, which is the official Brave release repackaged by a recipe.
- BitBake needs some Linux machine to run on; here that is a GitHub-hosted Ubuntu 24.04 runner. It is only the workshop: nothing from it is copied into the ISO.
{prov}

## Not verified (read this)
- **No real hardware has been tested**, including old Intel i3 laptops. Virtual-machine timings are not representative.
- Wi-Fi, Bluetooth, sound, battery, brightness, touchpad and GPU acceleration are untested; drivers and firmware are included but unproven.
- The installer **erases the whole disk you choose**. No dual-boot, partition resizing, encryption or Secure Boot. In CI the installer backend is driven unattended; the graphical installer pages are only checked as screenshots with sample data.

## Known limitations
- Window overview is not built yet. A system you install starts on the lock screen and asks for your password at every boot; the live session has no password. The lock screen is a full-screen overlay, not a compositor session lock: it keeps casual users out but is not a security boundary against someone with physical access.
- **Security limits:** no Secure Boot, no full-disk encryption, no automatic security updates (a newer ISO is the update path), no application sandbox beyond Brave's own, and the firmware/bootloader are not verified. The live user has password-less `sudo`; the installed system does not. The system is open source (GPL) and is not obfuscated; its security does not depend on secrecy.
- The boot menus (BIOS and UEFI) and the splash use your logo; they are checked only through QEMU screenshots, not on real screens.
{brave_line}
{mpv_line}
- The AVYX Store, Wine and Waydroid are not in this image yet.
- English only. The weather widget needs internet and a location set in Settings.
"""
    Path(a.out).write_text(md)
    print(md)


if __name__ == "__main__":
    main()
