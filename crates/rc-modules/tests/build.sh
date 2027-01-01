#!/bin/sh
# Builds the WebAssembly modules used by the tests into $1.
set -e
root=$(cd "$(dirname "$0")/../../.." && pwd)
out=${1:?where to put the modules}
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}/modules"
mkdir -p "$out"
for m in modules/nova-post modules/flat-rate modules/faq modules/stripe modules/liqpay crates/rc-modules/tests/bank crates/rc-modules/tests/hostile; do
  (cd "$root/$m" && cargo build --release --target wasm32-wasip2 --locked -q 2>/dev/null || cargo build --release --target wasm32-wasip2 -q)
  cp "$CARGO_TARGET_DIR/wasm32-wasip2/release/$(basename "$m" | tr - _).wasm" "$out/"
done
