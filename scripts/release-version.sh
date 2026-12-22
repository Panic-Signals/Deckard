#!/usr/bin/env bash
# The release version from a workflow's input or a release's tag: a leading "v" dropped,
# kept to what file names and bundle versions take. The tag, not the release's title: the
# version must be numbers (1.2.3) for the update check in the app, and the title is prose.
#
#   scripts/release-version.sh "<input or tag>"
set -euo pipefail
v="${1:-}"
v="${v#v}"
v="${v#V}"
v="$(printf '%s' "$v" | tr ' /' '--' | tr -cd 'A-Za-z0-9._+-')"
[ -n "$v" ] || { echo "no version in the release name or tag" >&2; exit 1; }
echo "$v"
