#!/bin/sh
set -eu
cd "$(dirname "$0")/../../src-tauri"
: "${DEPLOY_TOWER_LAB:?Set DEPLOY_TOWER_LAB to the disposable lab folder}"
export DEPLOY_TOWER_TEST_EXECUTABLE="${CARGO_TARGET_DIR:-$PWD/target}/debug/stage-tower"
cargo build --locked
cargo test --locked "$@" -- --ignored --test-threads=1
