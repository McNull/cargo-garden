#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH= cd "$(dirname "$0")" && pwd)
cd "$SCRIPT_DIR"

exec cargo run --manifest-path project/Cargo.toml -- --root ./playgrounds --git-init "$@"
