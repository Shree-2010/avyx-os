#!/bin/bash
# Looks for secrets (private keys, API keys, access tokens, passwords inside URLs) in text, never prints a whole secret:
# a finding shows the file, the line number, the rule and the first four characters of the match.
#
#   tools/secret-scan.sh tree DIR [--allow FILE] [--exclude-dir NAME]... [--strings GLOB]... [--files LIST]
#       scans every text file below DIR (with --files LIST: only the files named in LIST, one path relative to DIR per line);
#       with --strings the printable strings of the matching binaries are scanned too
#   tools/secret-scan.sh diff RANGE          scans the lines ADDED by the commits of RANGE (e.g. origin/debian..HEAD, or: -1 COMMIT)
#   tools/secret-scan.sh history             scans the lines added by every commit of every branch
#
# Exit status: 0 nothing found, 1 something found (after the allow list), 2 usage or tool error.
# The allow list has one line per exception: "<path regex>  <rule name or *>  # why"  (a rule is only skipped for those paths).
set -uo pipefail
shopt -s lastpipe

RULES=(
  'private-key|-----BEGIN ((RSA|EC|DSA|OPENSSH|ENCRYPTED|PGP) )?PRIVATE KEY( BLOCK)?-----'
  'github-token|gh[pousr]_[A-Za-z0-9]{36,}'
  'github-fine-grained-token|github_pat_[A-Za-z0-9_]{50,}'
  'aws-access-key|(AKIA|ASIA)[0-9A-Z]{16}'
  'google-api-key|AIza[0-9A-Za-z_-]{35}'
  'anthropic-key|sk-ant-[A-Za-z0-9_-]{20,}'
  'openai-style-key|\bsk-(proj|svcacct|admin)-[A-Za-z0-9_-]{40,}|\bsk-[A-Za-z0-9]{48}\b'
  'slack-token|xox[baprs]-[A-Za-z0-9-]{10,}'
  'gitlab-token|glpat-[A-Za-z0-9_-]{20,}'
  'npm-token|npm_[A-Za-z0-9]{36}'
  'stripe-live-key|[sr]k_live_[0-9A-Za-z]{20,}'
  'bearer-token|[Bb]earer [A-Za-z0-9._~+/=-]{30,}'
  'jwt|eyJ[A-Za-z0-9_-]{15,}\.eyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{10,}'
  'password-in-url|[a-z][a-z0-9+.-]*://[^/[:space:]:@"'"'"'$]{2,}:[^/[:space:]:@"'"'"'$]{3,}@[A-Za-z0-9.-]+'
  'secret-assignment|(api[_-]?key|apikey|secret|token|passwd|password|auth[_-]?key)[A-Za-z0-9_]*["'"'"']?[[:space:]]*[:=][[:space:]]*["'"'"'][A-Za-z0-9_+/=.-]{24,}["'"'"']'
)

die() { echo "secret-scan: $*" >&2; exit 2; }

mask() { # file:line:match -> file:line: first four characters of the match and its length
  awk -F: -v rule="$1" '{ f=$1; l=$2; m=$0; sub(/^[^:]*:[^:]*:/, "", m); printf "%s:%s: [%s] %s... (%d characters)\n", f, l, rule, substr(m,1,4), length(m) }'
}

allowed() { # file rule -> 0 when the allow list covers it
  [ -n "${ALLOW:-}" ] && [ -s "$ALLOW" ] || return 1
  local f="$1" r="$2" pat rule
  while IFS=$'\t ' read -r pat rule _; do
    case "$pat" in ''|'#'*) continue ;; esac
    if [[ "$f" =~ $pat ]] && { [ "$rule" = "*" ] || [ "$rule" = "$r" ]; }; then return 0; fi
  done < "$ALLOW"
  return 1
}

found=0
report() { # rule, lines "file:line:match" on stdin
  local rule="$1" line f
  while IFS= read -r line; do
    f="${line%%:*}"
    if allowed "$f" "$rule"; then continue; fi
    printf '%s\n' "$line" | mask "$rule"
    found=1
  done
}

scan_tree() {
  local dir="$1"; shift
  local excl=() strs=() flist=""
  ALLOW=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --allow) ALLOW="$2"; shift 2 ;;
      --exclude-dir) excl+=(--exclude-dir="$2"); shift 2 ;;
      --strings) strs+=("$2"); shift 2 ;;
      --files) flist="$2"; shift 2 ;;
      *) die "unknown option $1" ;;
    esac
  done
  [ -d "$dir" ] || die "not a directory: $dir"
  [ -z "$flist" ] || [ -f "$flist" ] || die "no such list: $flist"
  flist="$(realpath -m "$flist" 2>/dev/null || echo "$flist")"
  local r name re
  for r in "${RULES[@]}"; do
    name="${r%%|*}"; re="${r#*|}"
    if [ -n "$flist" ]; then
      ( cd "$dir" && xargs -r -d '\n' -a "$flist" grep -IEnoH -e "$re" -- 2>/dev/null ) | report "$name"
    else
      ( cd "$dir" && grep -rIEno "${excl[@]}" --exclude-dir=.git -e "$re" . 2>/dev/null ) | sed 's#^\./##' | report "$name"
    fi
  done
  # printable strings of binaries (the AVYX programs): a key compiled into a program would be found here
  local g f st
  st="$(mktemp)"
  for g in "${strs[@]}"; do
    while IFS= read -r f; do
      [ -f "$f" ] || continue
      strings -n 12 "$f" > "$st" 2>/dev/null
      for r in "${RULES[@]}"; do
        name="${r%%|*}"; re="${r#*|}"
        grep -Eno -e "$re" "$st" | sed "s#^#${f#"$dir"/}:#" | report "$name"
      done
    done < <(cd "$dir" && compgen -G "$g" | sed "s#^#$dir/#")
  done
  rm -f "$st"
}

scan_added() { # git log arguments on the command line; scans the "+" lines of the patches
  local rule name re
  for r in "${RULES[@]}"; do
    name="${r%%|*}"; re="${r#*|}"
    git log -p --no-color --no-textconv -U0 --format='commit %h' "$@" 2>/dev/null \
      | awk '/^commit /{c=$2; next} /^\+\+\+ b\//{f=substr($0,7); next} /^\+[^+]/ || /^\+$/ {print c ":" f ":" substr($0,2)}' \
      | grep -E -e "$re" | grep -avE 'x-access-token:\$\{|\$\{\{ *secrets|github\.token|GH_TOKEN' \
      | awk -F: '{ c=$1; f=$2; m=$0; sub(/^[^:]*:[^:]*:/,"",m); printf "%s:%s:%s\n", f, c, m }' \
      | while IFS= read -r l; do
          f="${l%%:*}"
          if allowed "$f" "$name"; then continue; fi
          printf '%s\n' "$l" | awk -F: -v rule="$name" '{ m=$0; sub(/^[^:]*:[^:]*:/,"",m); printf "%s (commit %s): [%s] %s... (%d characters)\n", $1, $2, rule, substr(m,1,4), length(m) }'
          echo FOUND >&3
        done 3>>"$FOUNDFILE"
  done
}

cmd="${1:-}"; shift || true
case "$cmd" in
  tree) [ $# -ge 1 ] || die "usage: tree DIR [options]"; scan_tree "$@" ;;
  diff)
    [ $# -ge 1 ] || die "usage: diff GIT_LOG_ARGUMENTS (a range such as A..B, or -1 COMMIT)"
    ALLOW="${ALLOW:-$(dirname "$0")/secret-allowlist.txt}"
    FOUNDFILE="$(mktemp)"; scan_added "$@"; [ -s "$FOUNDFILE" ] && found=1; rm -f "$FOUNDFILE" ;;
  history)
    ALLOW="${ALLOW:-$(dirname "$0")/secret-allowlist.txt}"
    FOUNDFILE="$(mktemp)"; scan_added --all; [ -s "$FOUNDFILE" ] && found=1; rm -f "$FOUNDFILE" ;;
  *) die "usage: $0 tree DIR [--allow FILE] | diff RANGE | history" ;;
esac
if [ "$found" -eq 0 ]; then echo "secret-scan: nothing found"; exit 0; fi
echo "secret-scan: FOUND secrets or secret-looking text (see above)"; exit 1
