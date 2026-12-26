#!/bin/bash
# Return a signing fingerprint only. Never print the certificate subject.
set -euo pipefail
pin="2a6e2a4e0fea96874c64dbc27e5d38f59da6c885b1a70e587cfe1c92d57f4387"
security find-identity -v -p codesigning "$@" 2>/dev/null |
  awk -F '"' '$2 ~ /^Developer ID Application: / {
    split($1, fields, " "); sub(/^.*\(/, "", $2); sub(/\)$/, "", $2)
    if (length(fields[2]) == 40 && fields[2] ~ /^[[:xdigit:]]+$/ &&
        length($2) == 10 && $2 ~ /^[A-Z0-9]+$/) print fields[2], $2
  }' |
  while read -r fingerprint team; do
    if [[ -n "${APPLE_TEAM_ID:-}" ]]; then
      [[ "$team" == "$APPLE_TEAM_ID" ]] || continue
    else
      [[ "$(printf '%s' "$team" | shasum -a 256 | cut -d' ' -f1)" == "$pin" ]] || continue
    fi
    printf '%s\n' "$fingerprint"
    break
  done
