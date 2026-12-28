#!/usr/bin/env bash
# Boot lab (CI, runs as root on an Ubuntu runner): the signed boot chain and the encrypted root on a small Debian 13 that is built here in a few
# minutes, set up the way the AVYX installer sets up a disk, then started in QEMU with the test harness (avyx-qemu):
#   - Secure Boot firmware (Microsoft keys): shim -> signed GRUB -> signed kernel, the passphrase typed on the serial console;
#   - the same disk after the installer's "signed boot chain" step (the plain grub-install result is tested first, to see what the step adds);
#   - three wrong passphrases: the system must not start;
#   - an unsigned EFI program: refused with Secure Boot on, started with it off.
# This is a test of the method and of the harness; the real thing (the ISO, the installer program) is tested by the release workflow.
set -euo pipefail
OUT="${OUT:-$PWD/lab-boot-out}"
HARNESS="${HARNESS:?path of the avyx-qemu program}"
UNSIGNED_ESP="${UNSIGNED_ESP:?directory made by make-unsigned-esp.sh}"
PASS="avyx-ci-luks-pass"
MNT=/mnt/avyx-lab-target
ESPMNT=/mnt/avyx-lab-esp
mkdir -p "$OUT"
exec > >(tee "$OUT/lab.log") 2>&1
IMG="$OUT/disk.raw"
LOOP=""
cleanup() {
  set +e
  mountpoint -q "$MNT" && umount -R "$MNT" 2>/dev/null
  mountpoint -q "$ESPMNT" && umount "$ESPMNT" 2>/dev/null
  cryptsetup close avyxroot 2>/dev/null
  [ -n "$LOOP" ] && losetup -d "$LOOP" 2>/dev/null
}
trap cleanup EXIT
fail=0
note() { echo; echo "=== $* ==="; }

note "runner"
uname -a
ls -l /dev/kvm || true
ls -l /usr/share/OVMF/ || true
qemu-system-x86_64 --version | head -1

note "disk: EFI system partition 512M, /boot 1G, LUKS2 container (the installer's encrypted layout)"
truncate -s 7G "$IMG"
LOOP="$(losetup -fP --show "$IMG")"
sfdisk "$LOOP" <<SFD
label: gpt
,512M,U
,1G,L
,,CA7D7CCB-63ED-4C53-861C-1742536059CC
SFD
partprobe "$LOOP" || true
udevadm settle
ESP="${LOOP}p1"
BOOT="${LOOP}p2"
LUKS="${LOOP}p3"
mkfs.vfat -F 32 -n AVYXEFI "$ESP" >/dev/null
mkfs.ext4 -F -q -m 0 -L AVYXBOOT "$BOOT"
printf %s "$PASS" | cryptsetup luksFormat --batch-mode --type luks2 --cipher aes-xts-plain64 --key-size 512 --hash sha256 \
  --pbkdf argon2id --pbkdf-memory 262144 --iter-time 2000 --key-file=- "$LUKS"
printf %s "$PASS" | cryptsetup open --type luks --key-file=- "$LUKS" avyxroot
mkfs.ext4 -F -q -m 1 -L AVYX /dev/mapper/avyxroot
cryptsetup luksDump "$LUKS" | sed -n 1,40p
mkdir -p "$MNT"
mount /dev/mapper/avyxroot "$MNT"
mkdir -p "$MNT/boot"
mount "$BOOT" "$MNT/boot"

note "debootstrap Debian 13 (minimal)"
SCRIPT=/usr/share/debootstrap/scripts/trixie
[ -e "$SCRIPT" ] || SCRIPT=/usr/share/debootstrap/scripts/sid
debootstrap --variant=minbase --arch=amd64 \
  --include=linux-image-amd64,initramfs-tools,cryptsetup,cryptsetup-initramfs,systemd-sysv,udev,kmod,mokutil,util-linux,fdisk,e2fsprogs,cpio,zstd \
  trixie "$MNT" http://deb.debian.org/debian "$SCRIPT" > "$OUT/debootstrap.log" 2>&1 || { tail -30 "$OUT/debootstrap.log"; exit 1; }
tail -3 "$OUT/debootstrap.log"

for d in dev dev/pts proc sys run; do
  mount --rbind "/$d" "$MNT/$d"
  mount --make-rslave "$MNT/$d"
done
croot() { chroot "$MNT" /usr/bin/env DEBIAN_FRONTEND=noninteractive LC_ALL=C "$@"; }
note "signed boot packages (the same ones the ISO carries)"
croot apt-get install -y --no-install-recommends grub2-common grub-common grub-efi-amd64-bin grub-efi-amd64-signed shim-signed efibootmgr \
  > "$OUT/apt-grub.log" 2>&1 || { tail -30 "$OUT/apt-grub.log"; exit 1; }
croot dpkg -l | awk '/^ii/ {print $2, $3}' | grep -E "^(shim|grub|linux-image|cryptsetup|mokutil)" || true

LUKS_UUID="$(blkid -s UUID -o value "$LUKS")"
ROOT_UUID="$(blkid -s UUID -o value /dev/mapper/avyxroot)"
BOOT_UUID="$(blkid -s UUID -o value "$BOOT")"
ESP_UUID="$(blkid -s UUID -o value "$ESP")"
cat > "$MNT/etc/fstab" <<FST
UUID=$ROOT_UUID / ext4 defaults,noatime 0 1
UUID=$BOOT_UUID /boot ext4 defaults,noatime 0 2
UUID=$ESP_UUID /boot/efi vfat umask=0077,shortname=winnt 0 2
FST
printf '# lab\navyxroot UUID=%s none luks,initramfs\n' "$LUKS_UUID" > "$MNT/etc/crypttab"
mkdir -p "$MNT/etc/cryptsetup-initramfs"
echo 'CRYPTSETUP=y' > "$MNT/etc/cryptsetup-initramfs/conf-hook"
HARDEN="slab_nomerge init_on_alloc=1 init_on_free=1 page_alloc.shuffle=1 randomize_kstack_offset=on vsyscall=none debugfs=off lockdown=integrity"
cat > "$MNT/etc/default/grub" <<GRB
GRUB_DEFAULT=0
GRUB_TIMEOUT_STYLE=hidden
GRUB_TIMEOUT=2
GRUB_DISTRIBUTOR="AVYX"
GRUB_CMDLINE_LINUX_DEFAULT="quiet loglevel=3 $HARDEN console=ttyS0,115200"
GRUB_CMDLINE_LINUX=""
GRUB_DISABLE_OS_PROBER=true
GRB
echo avyx-lab > "$MNT/etc/hostname"

# what the guest prints for the harness once it is up (the real guest agent does this on the real system)
mkdir -p "$MNT/usr/local/sbin"
cat > "$MNT/usr/local/sbin/avyx-lab-mark" <<'MRK'
#!/bin/sh
sb=unknown
for f in /sys/firmware/efi/efivars/SecureBoot-*; do [ -e "$f" ] && sb="$(od -An -tu1 -j4 -N1 "$f" | tr -d ' ')"; done
{
  echo "AVYX_MARK userspace uptime=$(cut -d' ' -f1 /proc/uptime)"
  echo "AVYX_MARK security_secureboot $([ "$sb" = 1 ] && echo enabled || echo "disabled($sb)")"
  echo "AVYX_MARK security_lockdown $(tr ' ' _ < /sys/kernel/security/lockdown 2>/dev/null)"
  if lsblk -rno TYPE,MOUNTPOINT | grep -q '^crypt /'; then echo "AVYX_MARK security_disk_encryption root_on_luks"; else echo "AVYX_MARK security_disk_encryption none"; fi
  echo "AVYX_MARK cmdline $(cat /proc/cmdline)"
  echo "AVYX_MARK luks_status $(cryptsetup status avyxroot 2>&1 | tr -s ' \n' ' ')"
  echo "AVYX_MARK shell_ready uptime=$(cut -d' ' -f1 /proc/uptime) lab=true"
  echo "AVYX_MARK done"
} > /dev/ttyS1
MRK
chmod +x "$MNT/usr/local/sbin/avyx-lab-mark"
cat > "$MNT/etc/systemd/system/avyx-lab-mark.service" <<'SVC'
[Unit]
Description=AVYX boot lab: report to the test harness
After=multi-user.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/avyx-lab-mark
[Install]
WantedBy=multi-user.target
SVC
croot systemctl enable avyx-lab-mark.service
croot systemctl set-default multi-user.target
echo 'root:lab' | croot chpasswd

note "initramfs (rebuilt after crypttab exists, as the installer does)"
croot update-initramfs -u -k all 2>&1 | tail -5
for f in "$MNT"/boot/initrd.img-*; do
  chroot "$MNT" lsinitramfs "/boot/$(basename "$f")" > /tmp/lsinitramfs.txt
  grep -i -E 'crypt|dm-' /tmp/lsinitramfs.txt | sort > "$OUT/initramfs-crypt-files.txt" || true
  for k in 'cryptroot/crypttab$|conf/conf.d/cryptroot$' 'sbin/cryptsetup$' 'dm-crypt\.ko'; do
    if grep -q -E "$k" /tmp/lsinitramfs.txt; then echo "initramfs has $k"; else echo "initramfs MISSING $k"; fail=1; fi
  done
done
XDIR=/tmp/initrd-x
mkdir -p "$MNT$XDIR"
initrd_name="$(find "$MNT/boot" -maxdepth 1 -name 'initrd.img-*' -printf '%f\n' | head -1)"
chroot "$MNT" unmkinitramfs "/boot/$initrd_name" "$XDIR" || echo "unmkinitramfs failed ($?)"
find "$MNT$XDIR" \( -path '*cryptroot/crypttab' -o -path '*conf/conf.d/cryptroot' \) -exec cp {} "$OUT/initramfs-crypttab.txt" \; || true
cat "$OUT/initramfs-crypttab.txt" 2>/dev/null || echo "(no crypttab copy found in the initramfs)"

note "GRUB for UEFI (what the installer runs)"
mkdir -p "$MNT/boot/efi"
mount "$ESP" "$MNT/boot/efi"
croot grub-install --target=x86_64-efi --efi-directory=/boot/efi --bootloader-id=AVYX --removable --no-nvram 2>&1 | tail -8
croot update-grub 2>&1 | tail -6
grep -m3 -E "^\s*linux\s" "$MNT/boot/grub/grub.cfg" || true
note "files on the EFI system partition after grub-install"
( cd "$MNT/boot/efi" && find . -type f -printf '%p %s\n' | sort && find . -type f -iname '*.efi' | sort | while read -r f; do sha256sum "$f"; done ) | tee "$OUT/esp-after-grub-install.txt"
find "$MNT/boot/efi" -name 'grub.cfg' | sort | while read -r f; do echo "--- $f"; cat "$f"; done | tee "$OUT/esp-grub-cfg-stubs.txt"
note "what the signed GRUB expects (prefix inside the signed image)"
strings -a "$MNT/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed" | grep -E "EFI/(debian|BOOT|AVYX|ubuntu)|/boot/grub|prefix" | sort -u | head -20 | tee "$OUT/signed-grub-strings.txt" || true
mkdir -p "$OUT/signed"
cp "$MNT/usr/lib/shim/shimx64.efi.signed" "$MNT/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed" "$OUT/signed/"
cp "$MNT/usr/lib/shim/mmx64.efi.signed" "$OUT/signed/" 2>/dev/null || true
ls -l "$OUT/signed"
sync
umount -R "$MNT"
for i in 1 2 3 4 5 6 7 8 9 10; do
  udevadm settle
  if cryptsetup close avyxroot; then break; fi
  echo "container still in use (try $i):"
  dmsetup info -c avyxroot || true
  grep -l -E "avyx-lab-target|avyxroot" /proc/[0-9]*/mountinfo 2>/dev/null | head -5 || true
  sleep 2
done
losetup -d "$LOOP"
LOOP=""
ls -l "$IMG"

H="$HARNESS"
note "TEST 1: the disk exactly as grub-install left it, Secure Boot firmware, passphrase typed on the serial console"
set +e
"$H" boot --disk "$IMG" --out "$OUT/t1-plain-grub-install" --mode uefi --secure-boot 1 --luks-pass "$PASS" --timeout 420 --mem 1024 --smp 1
t1=$?
set -e
echo "TEST 1 exit: $t1"

note "the installer's signed-boot-chain step, applied to the EFI system partition (bash twin of signed_boot_chain() in avyx-install)"
LOOP="$(losetup -fP --show "$IMG")"
udevadm settle
mkdir -p "$ESPMNT"
mount "${LOOP}p1" "$ESPMNT"
efi="$ESPMNT/EFI"
stub=""
for d in AVYX BOOT debian; do
  if [ -f "$efi/$d/grub.cfg" ]; then stub="$efi/$d/grub.cfg"; break; fi
done
echo "stub configuration found at: ${stub:-NONE}"
if [ -n "$stub" ]; then
  cp "$stub" /tmp/stub.cfg
  for pair in "BOOT BOOTX64.EFI" "AVYX shimx64.efi"; do
    dir="${pair%% *}"
    loader="${pair##* }"
    mkdir -p "${efi:?}/${dir:?}"
    cp "$OUT/signed/shimx64.efi.signed" "${efi:?}/${dir:?}/${loader:?}"
    cp "$OUT/signed/grubx64.efi.signed" "${efi:?}/${dir:?}/grubx64.efi"
    if [ -f "$OUT/signed/mmx64.efi.signed" ]; then cp "$OUT/signed/mmx64.efi.signed" "${efi:?}/${dir:?}/mmx64.efi"; fi
    rm -f "${efi:?}/${dir:?}/fbx64.efi" "${efi:?}/${dir:?}/BOOTX64.CSV"
  done
  for dir in BOOT AVYX debian; do
    mkdir -p "${efi:?}/${dir:?}"
    cp /tmp/stub.cfg "${efi:?}/${dir:?}/grub.cfg"
    rm -f "${efi:?}/${dir:?}/BOOTX64.CSV"
  done
  rm -f "${efi:?}/debian/fbx64.efi"
fi
( cd "$ESPMNT" && find . -type f -printf '%p %s\n' | sort ) | tee "$OUT/esp-after-signed-chain.txt"
umount "$ESPMNT"
losetup -d "$LOOP"
LOOP=""

note "TEST 2: the same disk after the signed-boot-chain step"
set +e
"$H" boot --disk "$IMG" --out "$OUT/t2-signed-chain" --mode uefi --secure-boot 1 --luks-pass "$PASS" --timeout 420 --mem 1024 --smp 1
t2=$?
set -e
echo "TEST 2 exit: $t2"

note "TEST 3: three wrong passphrases: the system must not start"
set +e
"$H" boot --disk "$IMG" --out "$OUT/t3-wrong-passphrase" --mode uefi --secure-boot 1 --luks-pass "wrong-passphrase-1234" --luks-wrong 1 --timeout 420 --mem 1024 --smp 1
echo "TEST 3 exit (non-zero is expected: no desktop): $?"
set -e

note "TEST 4: an unsigned EFI program: refused with Secure Boot on, started with it off"
set +e
"$H" sbtest --esp "$UNSIGNED_ESP" --out "$OUT/t4-unsigned-loader"
t4=$?
set -e
echo "TEST 4 exit: $t4"

note "verdict"
set +e
python3 - "$OUT" "$t1" "$t2" "$t4" <<'PY'
import json, sys, os
out, t1, t2, t4 = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
def load(p):
    try:
        return json.load(open(os.path.join(out, p)))
    except Exception as e:
        return {"error": str(e)}
def mark(v, n):
    l = (v.get("marks", {}).get(n, {}) or {}).get("line", "")
    return l.replace("AVYX_MARK " + n, "").strip()
rows = []
for name, d in (("1 plain grub-install result", "t1-plain-grub-install"), ("2 after signed-boot-chain step", "t2-signed-chain")):
    v = load(d + "/result-uefi.json")
    sb = mark(v, "security_secureboot")
    luks = mark(v, "security_disk_encryption")
    ok = bool(v.get("reached_userspace")) and sb.startswith("enabled") and luks.startswith("root_on_luks")
    rows.append((name, ok, f"userspace={v.get('reached_userspace')} secureboot={sb or '?'} root={luks or '?'} prompts_answered={v.get('luks_prompts_answered')} stopped={v.get('reason_stopped')}"))
v3 = load("t3-wrong-passphrase/result-uefi.json")
ok3 = (not v3.get("reached_userspace")) and v3.get("luks_prompts_answered", 0) >= 3
rows.append(("3 wrong passphrase rejected", ok3, f"prompts_answered={v3.get('luks_prompts_answered')} userspace={v3.get('reached_userspace')} stopped={v3.get('reason_stopped')}"))
v4 = load("t4-unsigned-loader/unsigned-loader.json")
rows.append(("4 unsigned loader refused under Secure Boot", bool(v4.get("refused_by_secure_boot")), json.dumps(v4)))
good = True
with open(os.path.join(out, "LAB-RESULT.md"), "w") as f:
    for n, ok, d in rows:
        line = f"{'PASS' if ok else 'FAIL'}  {n}: {d}"
        print(line)
        f.write(line + "\n")
# test 1 is informational (it shows whether the signed-boot-chain step is needed); 2, 3 and 4 decide
for n, ok, d in rows:
    if not n.startswith("1") and not ok:
        good = False
sys.exit(0 if good else 1)
PY
rc=$?
[ "$fail" = 0 ] || { echo "the initramfs of the lab system lacks the unlock code"; rc=1; }
exit "$rc"
