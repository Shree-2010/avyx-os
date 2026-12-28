#!/usr/bin/env bash
# Builds a directory that QEMU shows to a guest as a FAT disk. EFI/BOOT/BOOTX64.EFI in it is a GRUB image that is NOT signed. When it
# runs it prints "AVYX_MARK unsigned_loader_ran" on the second serial port (the test harness's mark channel) and powers the machine off.
# With Secure Boot enforced the firmware must refuse to start it; with plain firmware it must run (that proves the test program works).
set -euo pipefail
dir="${1:?usage: make-unsigned-esp.sh DIR}"
rm -rf "$dir"
mkdir -p "$dir/EFI/BOOT"
cfg="$(mktemp)"
trap 'rm -f "$cfg"' EXIT
cat > "$cfg" <<'CFG'
serial --unit=1 --speed=115200 --word=8 --parity=no --stop=1
terminal_input serial
terminal_output serial
echo "AVYX_MARK unsigned_loader_ran"
sleep 2
halt
CFG
grub-mkstandalone -O x86_64-efi -o "$dir/EFI/BOOT/BOOTX64.EFI" "boot/grub/grub.cfg=$cfg"
ls -l "$dir/EFI/BOOT/BOOTX64.EFI"
# it must really be unsigned (no Authenticode signature): the PE security directory is empty
python3 - "$dir/EFI/BOOT/BOOTX64.EFI" <<'PY'
import struct, sys
b = open(sys.argv[1], "rb").read()
pe = struct.unpack_from("<I", b, 0x3C)[0]
assert b[pe:pe+4] == b"PE\0\0", "not a PE file"
opt = pe + 24
magic = struct.unpack_from("<H", b, opt)[0]
dd = opt + (112 if magic == 0x20B else 96)
sec_rva, sec_size = struct.unpack_from("<II", b, dd + 4 * 8)
print("certificate table size:", sec_size)
sys.exit(1 if sec_size else 0)
PY
