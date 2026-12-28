#!/bin/bash
# Measures the hardening of compiled programs (ELF files) and says so with numbers, so no claim is needed.
#
#   tools/elf-check.sh [--report FILE] [--require-canary] [--root DIR] [--list LISTFILE] FILE...
#
# For every file it reports (what a PROGRAM must have to be hard to exploit, read from the file itself):
#   pie       position independent executable (the program is loaded at a random address)             gated
#   relro     GNU_RELRO segment AND immediate binding (BIND_NOW) = "full": the tables that point at library code
#             become read only after start-up, so they cannot be overwritten to redirect calls            gated
#   nx        the stack is not executable (GNU_STACK without the E flag)                                gated
#   rpath     no RPATH/RUNPATH that points into a build directory                                       gated
#   stripped  no symbol table and no debug sections (nothing that names functions or source lines)      gated
#   canary    stack protector (the C runtime function __stack_chk_fail is imported); gated only with
#             --require-canary (C programs). The Rust toolchain on stable does not offer it.
#   fortify   number of checked libc functions imported (_FORTIFY_SOURCE); informational
#   cet       IBT/SHSTK markers (Intel control-flow protection) present; informational
#   paths     number of build-machine paths found in the file (/home/, /root/, /work/, the cargo registry); informational
#
# --root DIR shortens the printed names (DIR/usr/bin/x is shown as usr/bin/x). --list LISTFILE names more files, one per line.
# --report FILE also writes one `key=value` line per file and a total (used by the release notes).
# Exit status: 0 every gated property holds for every file, 1 at least one does not, 2 usage or tool error.
set -uo pipefail

REPORT=""; CANARY=0; ROOT=""; FILES=()
while [ $# -gt 0 ]; do
  case "$1" in
    --report) REPORT="$2"; shift 2 ;;
    --require-canary) CANARY=1; shift ;;
    --root) ROOT="${2%/}"; shift 2 ;;
    --list) [ -f "$2" ] || { echo "elf-check: no such list: $2" >&2; exit 2; }; while IFS= read -r l; do [ -n "$l" ] && FILES+=("$l"); done < "$2"; shift 2 ;;
    -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
    -*) echo "elf-check: unknown option $1" >&2; exit 2 ;;
    *) FILES+=("$1"); shift ;;
  esac
done
[ ${#FILES[@]} -gt 0 ] || { echo "usage: $0 [--report FILE] [--require-canary] [--root DIR] [--list LISTFILE] FILE..." >&2; exit 2; }
for t in readelf strings awk grep; do command -v "$t" >/dev/null || { echo "elf-check: $t is needed" >&2; exit 2; }; done

TMP="$(mktemp -d)"; trap 'rm -rf "${TMP:?}"' EXIT
# build-machine paths that must not be in a released program
PATHS_RE='/home/[A-Za-z0-9_.-]+/|/root/|/work/|/__w/|/github/workspace|/runner/|\.cargo/registry|/tmp/avyx'

fails=0; total=0; ok_all=0
[ -n "$REPORT" ] && : > "$REPORT"
printf '%-44s %-4s %-7s %-3s %-6s %-8s %-6s %-7s %-4s %s\n' file pie relro nx rpath stripped canary fortify cet paths

for f in "${FILES[@]}"; do
  if [ ! -f "$f" ]; then echo "elf-check: missing $f" >&2; fails=$((fails + 1)); continue; fi
  name="$f"; [ -n "$ROOT" ] && name="${f#"$ROOT"/}"
  readelf -hW "$f" > "$TMP/h" 2>/dev/null || { echo "$name: not an ELF file, skipped"; continue; }
  readelf -lW "$f" > "$TMP/l" 2>/dev/null
  readelf -dW "$f" > "$TMP/d" 2>/dev/null
  readelf -SW "$f" > "$TMP/s" 2>/dev/null
  readelf --dyn-syms -W "$f" > "$TMP/y" 2>/dev/null
  readelf -nW "$f" > "$TMP/n" 2>/dev/null
  strings -n 6 "$f" > "$TMP/str" 2>/dev/null
  total=$((total + 1))

  pie=no;  grep -Eq 'Type:[[:space:]]+DYN' "$TMP/h" && pie=yes
  relro=none
  if grep -q 'GNU_RELRO' "$TMP/l"; then
    relro=partial
    if grep -Eq 'BIND_NOW|Flags:.*\bNOW\b' "$TMP/d"; then relro=full; fi
  fi
  nx=no
  if grep -q 'GNU_STACK' "$TMP/l"; then
    flg="$(awk '$1=="GNU_STACK"{print $7}' "$TMP/l")"
    case "$flg" in *E*) nx=no ;; *) nx=yes ;; esac
  fi
  rpath=none
  if grep -Eq '\((RPATH|RUNPATH)\)' "$TMP/d"; then
    rv="$(grep -E '\((RPATH|RUNPATH)\)' "$TMP/d" | sed -E 's/.*\[(.*)\].*/\1/' | head -1)"
    # a path made of $ORIGIN or of the system's own library directories is fine; anything else points at a build directory
    if printf '%s' "$rv" | grep -Eq '^(\$ORIGIN[^:]*|/usr/lib[^:]*|/lib[^:]*)(:(\$ORIGIN[^:]*|/usr/lib[^:]*|/lib[^:]*))*$'; then rpath=ok; else rpath=BAD; fi
  fi
  stripped=yes
  if grep -Eq '[[:space:]]\.symtab[[:space:]]|[[:space:]]\.debug_' "$TMP/s"; then stripped=no; fi
  canary=no;  grep -q '__stack_chk_fail' "$TMP/y" && canary=yes
  fortify="$(grep -Eo '__[a-z0-9_]+_chk\b' "$TMP/y" | grep -v '^__stack_chk' | sort -u | wc -l)"
  cet=no; grep -Eq 'IBT|SHSTK' "$TMP/n" && cet=yes
  paths="$(grep -Ec "$PATHS_RE" "$TMP/str" || true)"

  bad=""
  [ "$pie" = yes ]       || bad="$bad pie"
  [ "$relro" = full ]    || bad="$bad relro"
  [ "$nx" = yes ]        || bad="$bad nx"
  [ "$rpath" != BAD ]    || bad="$bad rpath"
  [ "$stripped" = yes ]  || bad="$bad stripped"
  [ "$CANARY" -eq 0 ] || [ "$canary" = yes ] || bad="$bad canary"
  printf '%-44s %-4s %-7s %-3s %-6s %-8s %-6s %-7s %-4s %s%s\n' "$name" "$pie" "$relro" "$nx" "$rpath" "$stripped" "$canary" "$fortify" "$cet" "$paths" "${bad:+   <-- FAILS:$bad}"
  if [ -n "$bad" ]; then fails=$((fails + 1)); else ok_all=$((ok_all + 1)); fi
  [ -n "$REPORT" ] && echo "file=$name pie=$pie relro=$relro nx=$nx rpath=$rpath stripped=$stripped canary=$canary fortify=$fortify cet=$cet paths=$paths ok=$([ -z "$bad" ] && echo yes || echo no)" >> "$REPORT"
done
echo "elf-check: $total programs, $ok_all with every gated property, $fails failing"
[ -n "$REPORT" ] && echo "total=$total ok=$ok_all failing=$fails" >> "$REPORT"
[ "$total" -gt 0 ] || { echo "elf-check: no ELF files were given" >&2; exit 2; }
[ "$fails" -eq 0 ]
