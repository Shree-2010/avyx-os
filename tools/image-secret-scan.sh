#!/bin/bash
# Looks for keys, tokens and passwords in what AVYX put into an image, and for files that must never be shipped.
#
#   tools/image-secret-scan.sh TREE REPORT
#
# TREE is the root of the image (the live-build "chroot" folder, or an unpacked filesystem.squashfs). A file that a Debian package owns
# came from the Debian archive and cannot hold an AVYX secret, so those files are only counted. Everything else, the files that AVYX
# staged and the files the build generated (host keys, caches, logs, shell history), is scanned as text, and the printable strings of the
# AVYX programs are scanned too: a key compiled into a program would be found there. Never prints a secret: a finding shows the file,
# the line, the rule and the first four characters.
# The report ends with `RESULT=clean` or `RESULT=FOUND`; the exit status is 0 when clean, 1 when something was found, 2 on a tool error.
set -uo pipefail
TREE="${1:?usage: image-secret-scan.sh TREE REPORT}"; REPORT="${2:?usage: image-secret-scan.sh TREE REPORT}"
HERE="$(cd "$(dirname "$0")" && pwd)"
ALLOW="$HERE/secret-allowlist.txt"
[ -d "$TREE/var/lib/dpkg/info" ] || { echo "image-secret-scan: $TREE has no dpkg database, it is not an image tree" >&2; exit 2; }
W="$(mktemp -d)"; trap 'rm -rf "${W:?}"' EXIT

# every path a package owns (the usr merge: /bin/x is /usr/bin/x)
cat "$TREE"/var/lib/dpkg/info/*.list | sed -E 's#^/(bin|sbin|lib|lib32|lib64|libx32)/#/usr/\1/#' | LC_ALL=C sort -u > "$W/owned"
# every regular file of the image
( cd "$TREE" && find . -xdev -type f -printf '/%P\n' ) | LC_ALL=C sort -u > "$W/all"
LC_ALL=C comm -23 "$W/all" "$W/owned" > "$W/unowned"
sed 's#^/##' "$W/unowned" > "$W/unowned-rel"
n_all="$(wc -l < "$W/all")"; n_unowned="$(wc -l < "$W/unowned")"; n_owned=$((n_all - n_unowned))

allowed() { # path rule -> 0 when the allow list covers it
  [ -s "$ALLOW" ] || return 1
  local f="$1" r="$2" pat rule
  while IFS=$'\t ' read -r pat rule _; do
    case "$pat" in ''|'#'*) continue ;; esac
    if [[ "$f" =~ $pat ]] && { [ "$rule" = "*" ] || [ "$rule" = "$r" ]; }; then return 0; fi
  done < "$ALLOW"
  return 1
}

found=0
{
  echo "image-secret-scan of $TREE"
  echo "files in the image: $n_all; owned by Debian packages (not scanned, they come from the Debian archive): $n_owned; the others (AVYX files and files made by the build, scanned): $n_unowned"

  # files that hold or invite secrets, by name (only among the files no package owns)
  NAMES_RE='(^|/)(id_(rsa|dsa|ecdsa|ed25519)|\.git-credentials|\.netrc|\.npmrc|\.pypirc|\.pgpass|\.my\.cnf|\.bash_history|\.zsh_history|\.python_history|\.lesshst|\.viminfo|credentials\.json|ssh_host_[a-z0-9]+_key|hosts\.yml)$|\.(pem|p12|pfx|jks|keystore)$|(^|/)\.(aws|ssh|gnupg|docker)/'
  sens=0
  while IFS= read -r f; do
    if allowed "$f" "sensitive-file"; then continue; fi
    echo "sensitive file name: $f"; sens=$((sens + 1))
  done < <(grep -E "$NAMES_RE" "$W/unowned-rel" || true)
  echo "files with names that hold secrets: $sens"
  [ "$sens" -eq 0 ] || found=1

  # a machine id that is already filled in would be the same on every computer that the image is installed on
  mid="$(tr -d '[:space:]' < "$TREE/etc/machine-id" 2>/dev/null || true)"
  if [ -n "$mid" ] && [ "$mid" != "uninitialized" ]; then echo "etc/machine-id is not empty (${mid:0:4}...)"; found=1; else echo "etc/machine-id: empty (each computer makes its own)"; fi

  # secret patterns in text files and in the strings of the AVYX programs
  "$HERE/secret-scan.sh" tree "$TREE" --allow "$ALLOW" --files "$W/unowned-rel" --strings 'usr/bin/avyx-*' --strings 'opt/avyx/compositor/bin/labwc' > "$W/scan.txt" 2>&1
  src=$?
  cat "$W/scan.txt"
  [ "$src" -eq 0 ] || found=1
  if [ "$found" -eq 0 ]; then echo "RESULT=clean"; else echo "RESULT=FOUND"; fi
} > "$REPORT" 2>&1
cat "$REPORT"
[ "$found" -eq 0 ]
