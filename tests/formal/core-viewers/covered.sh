#!/bin/sh
set -eu

export LC_ALL=C
root=$(git rev-parse --show-toplevel)
cd "$root"
record=tests/formal/core-viewers/covered.sha256
skill=.agents/skills/core-viewers/SKILL.md

listed=$(sed -n 's/^| `\([^`]*\)` |.*/\1/p' "$skill" | sort -u)

if [ "${1:-}" = record ]; then
    sha256sum $listed >"$record"
    exit 0
fi

if [ "$(awk '{print $2}' "$record" | sort -u)" != "$listed" ]; then
    echo "$skill and $record name different covered files."
    echo "Run: sh tests/formal/core-viewers/covered.sh record"
    exit 1
fi
if ! sha256sum --check --quiet --strict "$record"; then
    echo "Covered code changed since the model was last matched to it."
    echo "Read each diff against tests/formal/core-viewers/CoreViewers.tla and update the model first, then run: sh tests/formal/core-viewers/covered.sh record"
    exit 1
fi
