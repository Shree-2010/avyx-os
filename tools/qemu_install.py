#!/usr/bin/env python3
"""CI install test. Boots the live ISO in QEMU (UEFI or legacy BIOS) with a blank virtual disk, lets the guest run the
installer backend unattended (the VM's DMI serial "AVYX-CI-INSTALL-<user>" triggers avyx-autoinstall.service),
waits for the guest to power off, then boots ONLY the installed disk and requires the AVYX desktop to come up.

Exit code 0 only if both the installation and the boot of the installed system succeeded.
Standard library only (imports helpers from qemu_boot.py next to it).
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from qemu_boot import Qmp, find_ovmf  # noqa: E402


def phase_install(args, out):
    mode = args.mode
    disk = out / "disk.raw"
    with open(disk, "wb") as f:
        f.truncate(int(args.disk_gb) * 1024 ** 3)
    serial = out / f"install-serial-{mode}.log"
    marks_log = out / f"install-marks-{mode}.log"
    sock = out / f"install-qmp-{mode}.sock"
    shots = out / f"install-shots-{mode}"
    shots.mkdir(exist_ok=True)
    for p in (serial, marks_log, sock):
        if p.exists():
            p.unlink()
    kvm = os.path.exists("/dev/kvm") and os.access("/dev/kvm", os.R_OK | os.W_OK)
    cmd = [
        "qemu-system-x86_64", "-machine", "q35", "-accel", "kvm" if kvm else "tcg,thread=multi", "-cpu", args.cpu,
        "-smp", str(args.smp), "-m", str(args.mem), "-display", "none", "-vga", "std",
        "-serial", f"file:{serial}", "-serial", f"file:{marks_log}",
        "-smbios", f"type=1,serial=AVYX-CI-INSTALL-{args.user},family=AVYX-CI", "-qmp", f"unix:{sock},server=on,wait=off",
        "-no-reboot", "-nic", "user,model=e1000", "-device", "virtio-rng-pci",
        "-drive", f"file={disk},if=none,id=target,format=raw", "-device", "virtio-blk-pci,drive=target",
        "-cdrom", args.iso, "-boot", "order=d",
    ]
    if mode == "uefi":
        code, varsf = find_ovmf()
        vars_copy = out / f"OVMF_VARS-install-{mode}.fd"
        shutil.copy(varsf, vars_copy)
        cmd += ["-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={code}",
                "-drive", f"if=pflash,format=raw,unit=1,file={vars_copy}"]
    print("QEMU (install):", " ".join(cmd), flush=True)
    qlog = open(out / f"install-qemu-{mode}.log", "w")
    t0 = time.time()
    proc = subprocess.Popen(cmd, stdout=qlog, stderr=subprocess.STDOUT)
    qmp = Qmp(str(sock))
    marks, seen, last_shot, n_shots = {}, 0, -999.0, 0
    reason = "timeout"
    try:
        while True:
            time.sleep(1)
            el = time.time() - t0
            if proc.poll() is not None:
                reason = "guest powered off"
                break
            if el > args.install_timeout:
                break
            if marks_log.exists():
                with open(marks_log, "rb") as f:
                    f.seek(seen)
                    chunk = f.read()
                    seen += len(chunk)
                for line in chunk.decode("utf-8", "replace").splitlines():
                    m = re.search(r"AVYX_MARK\s+(\S+)(.*)", line)
                    if m and m.group(1).startswith("install"):
                        marks.setdefault(m.group(1), {"wall_s": round(el, 1), "line": m.group(0).strip()})
                        if m.group(1) in ("install_log", "install_logfile"):
                            marks[m.group(1)]["line"] = marks[m.group(1)]["line"]
                        print(f"[{el:7.1f}s] {m.group(0).strip()}", flush=True)
                        # keep every progress line for the evidence file
                        with open(out / f"install-progress-{mode}.log", "a") as pf:
                            pf.write(f"[{el:7.1f}s] {m.group(0).strip()}\n")
            if el - last_shot >= 20:
                qmp.cmd("screendump", filename=str(shots / f"install-{int(el):04d}s.png"), format="png")
                last_shot = el
                n_shots += 1
    finally:
        try:
            qmp.cmd("quit")
        except Exception:
            pass
        try:
            proc.wait(timeout=20)
        except Exception:
            proc.kill()
    ok = "install_done" in marks and "install_failed" not in marks
    return ok, {"reason": reason, "marks": marks, "wall_seconds": round(time.time() - t0, 1),
                "accel": "kvm" if kvm else "tcg"}, disk


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--iso", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--mode", choices=["uefi", "bios"], required=True)
    ap.add_argument("--user", default="student")
    ap.add_argument("--disk-gb", default="10")
    ap.add_argument("--mem", type=int, default=4096)
    ap.add_argument("--smp", type=int, default=2)
    ap.add_argument("--cpu", default="SandyBridge")
    ap.add_argument("--install-timeout", type=int, default=1500)
    ap.add_argument("--boot-timeout", type=int, default=600)
    args = ap.parse_args()
    out = Path(args.out) / args.mode
    out.mkdir(parents=True, exist_ok=True)

    ok, info, disk = phase_install(args, out)
    result = {"mode": args.mode, "user": args.user, "install_ok": ok, **{k: v for k, v in info.items() if k != "marks"},
              "install_marks": {k: v["line"] for k, v in info["marks"].items() if k not in ("install_log", "install_logfile")}}
    boot_ok = False
    if ok:
        bdir = out / "installed-boot"
        r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "qemu_boot.py"),
                            "--disk", str(disk), "--out", str(bdir), "--mode", args.mode,
                            "--timeout", str(args.boot_timeout), "--cpu", args.cpu, "--mem", str(args.mem), "--smp", str(args.smp)])
        boot_ok = r.returncode == 0
        result["installed_system_boot_exit"] = r.returncode
    result["installed_system_reached_desktop"] = boot_ok
    try:
        disk.unlink()
    except OSError:
        pass
    (out / f"install-result-{args.mode}.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result, indent=2))
    sys.exit(0 if (ok and boot_ok) else 1)


if __name__ == "__main__":
    main()
