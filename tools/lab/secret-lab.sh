#!/bin/bash
# LAB: runs avyx-secret against the real GNOME Keyring (the Secret Service of the image) on Debian 13 and shows what is, and what is not, left on the disk.
#   tools/lab/secret-lab.sh /path/to/avyx-secret OUTDIR
# What it proves: a value stored with avyx-secret can be read back, listed by name only, handed to a program through its environment only, deleted,
# and the keyring file on the disk does not contain the value in plain text. What it does not prove: unlocking at a real login (PAM) on a desktop.
set -u
BIN="${1:?usage: secret-lab.sh AVYX_SECRET_BINARY OUTDIR}"; OUT="${2:?}"
mkdir -p "$OUT"
LOG="$OUT/secret-lab.log"; RES="$OUT/LAB-RESULT.md"
: > "$LOG"; : > "$RES"
fail=0
say() { echo "$*" | tee -a "$LOG"; }
ok()  { echo "PASS  $*" | tee -a "$RES" "$LOG"; }
bad() { echo "FAIL  $*" | tee -a "$RES" "$LOG"; fail=1; }

export HOME=/root
export XDG_RUNTIME_DIR=/run/avyx-lab; mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
KR="$HOME/.local/share/keyrings"
VALUE="avyx-lab-VALUE-$(head -c 12 /dev/urandom | od -An -tx1 | tr -d ' \n')"   # a value that cannot be in any file by accident

inner() {
  # a private session bus, the keyring unlocked with a password read from standard input (what the login does through PAM), then the secrets service started
  printf '%s' 'avyx-lab-login-password' | gnome-keyring-daemon --daemonize --login >> "$LOG" 2>&1
  eval "$(gnome-keyring-daemon --start --daemonize --components=secrets 2>> "$LOG")"
  export GNOME_KEYRING_CONTROL SSH_AUTH_SOCK

  say "== check"
  if "$BIN" check >> "$LOG" 2>&1; then ok "check: the keyring answers"; else bad "check: the keyring does not answer"; fi

  say "== set from standard input"
  if printf '%s' "$VALUE" | "$BIN" set lab-api-key >> "$LOG" 2>&1; then ok "set: stored"; else bad "set: refused"; fi

  say "== get (piped)"
  got="$("$BIN" get lab-api-key 2>> "$LOG")"
  if [ "$got" = "$VALUE" ]; then ok "get: the value comes back unchanged"; else bad "get: got a different value (${#got} characters)"; fi

  say "== raw output of secret-tool search (throw-away random value; for finding out the real output format)"
  secret-tool search --all service avyx-secret > "$OUT/raw-search-all.out" 2> "$OUT/raw-search-all.err"; echo "exit status $?" >> "$OUT/raw-search-all.err"
  secret-tool search service avyx-secret > "$OUT/raw-search-one.out" 2> "$OUT/raw-search-one.err"; echo "exit status $?" >> "$OUT/raw-search-one.err"
  secret-tool --version >> "$OUT/raw-search-all.err" 2>&1 || true

  say "== list shows the name and no value"
  "$BIN" list > "$OUT/list.txt" 2>> "$LOG"
  if grep -qx 'lab-api-key' "$OUT/list.txt"; then ok "list: the name is listed"; else bad "list: the name is missing"; fi
  if grep -q "$VALUE" "$OUT/list.txt"; then bad "list: PRINTED THE VALUE"; else ok "list: no value is printed"; fi

  say "== run: the value is in the child's environment only"
  child="$("$BIN" run lab-api-key=LAB_TOKEN -- sh -c 'printf %s "$LAB_TOKEN"' 2>> "$LOG")"
  if [ "$child" = "$VALUE" ]; then ok "run: the program got the value in its environment"; else bad "run: the program did not get the value"; fi
  if [ -z "${LAB_TOKEN:-}" ]; then ok "run: the calling shell did not get it"; else bad "run: the calling shell has the value"; fi

  say "== the value is not in the command line of any process while a program runs with it"
  "$BIN" run lab-api-key -- sh -c 'sleep 3' &
  sleep 1
  # (the pattern has one character in brackets so that the grep process itself, whose command line holds the pattern, does not match)
  pat="${VALUE:0:1}[${VALUE:1:1}]${VALUE:2}"
  if ps -eo args | grep -q "$pat"; then bad "the value shows in a process list"; else ok "the value is not in any process command line"; fi
  wait

  say "== the keyring file on the disk does not hold the value in plain text"
  sync
  if [ -d "$KR" ] && ls "$KR" > "$OUT/keyring-files.txt" 2>&1 && [ -s "$OUT/keyring-files.txt" ]; then
    if grep -rqF "$VALUE" "$KR" 2>/dev/null; then bad "the plain value is in the keyring files"; else ok "the keyring files ($(tr '\n' ' ' < "$OUT/keyring-files.txt")) do not contain the plain value"; fi
  else
    say "no keyring file was written yet (the daemon keeps it in memory until it is saved)"; ls -la "$HOME/.local/share" >> "$LOG" 2>&1
    bad "no keyring file to inspect"
  fi

  say "== delete"
  "$BIN" delete lab-api-key >> "$LOG" 2>&1
  if "$BIN" get lab-api-key > /dev/null 2>&1; then bad "delete: the secret can still be read"; else ok "delete: the secret is gone"; fi
  if "$BIN" list | grep -qx 'lab-api-key'; then bad "delete: the name is still listed"; else ok "delete: the name is no longer listed"; fi

  say "== bad names are refused before the keyring is asked"
  if printf x | "$BIN" set 'bad name' >> "$LOG" 2>&1; then bad "a name with a space was accepted"; else ok "a bad name is refused"; fi
}

export BIN OUT LOG RES VALUE KR
export -f inner say ok bad
dbus-run-session -- bash -c inner >> "$LOG" 2>&1
rc=$?
say "dbus-run-session exit status: $rc"
[ "$rc" -eq 0 ] || fail=1
ls -la "$KR" > "$OUT/keyring-sizes.txt" 2>&1   # names and sizes only: the keyring file itself is not kept as evidence
echo >> "$RES"
# the checks ran in a child shell: the result file, not a variable, tells how they went
if [ "$fail" -eq 0 ] && grep -q '^PASS' "$RES" && ! grep -q '^FAIL' "$RES"; then echo "OVERALL: PASS" | tee -a "$RES"; exit 0; else echo "OVERALL: FAIL" | tee -a "$RES"; exit 1; fi
