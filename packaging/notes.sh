#!/bin/bash
# The text for the page of a release: its part of CHANGELOG.md, and how to install it.
#
#     packaging/notes.sh 0.1.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
changes=$(awk -v start="## $version" '$0 == start { on = 1; next } /^## / { on = 0 } on' CHANGELOG.md)
if [ -z "${changes//[[:space:]]/}" ]; then
    echo "CHANGELOG.md has nothing about $version." >&2
    exit 1
fi
sed "s/@VERSION@/$version/g" - packaging/install.md <<< "$changes"
