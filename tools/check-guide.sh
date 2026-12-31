#!/bin/sh
# Builds the module exactly as docs/module-guide.md shows it: an example that does not compile is worse than none.
set -e
cd "$(dirname "$0")/.."
dir=modules/guide-check
trap 'rm -rf "$dir"' EXIT
rm -rf "$dir"; mkdir -p "$dir/src"
node - "$dir" <<'JS'
const fs = require('node:fs');
const text = fs.readFileSync('docs/module-guide.md', 'utf8');
const blocks = [...text.matchAll(/```(\w*)\n([\s\S]*?)```/g)].map(([, lang, code]) => ({ lang, code }));
const save = (name, lang, mark) => fs.writeFileSync(`${process.argv[2]}/${name}`, blocks.find((b) => b.lang === lang && b.code.includes(mark)).code);
save('Cargo.toml', 'toml', '[package]');
save('module.toml', 'toml', '[provides]');
save('settings.schema.json', 'json', '"properties"');
save('src/lib.rs', 'rust', 'module!');
JS
target="${CARGO_TARGET_DIR:-$PWD/target}/modules"
(cd "$dir" && CARGO_TARGET_DIR="$target" RUSTFLAGS="-D warnings" cargo build --release --target wasm32-wasip2 -q)
cargo run -q -p rustcart -- module pack "$dir" --wasm "$target/wasm32-wasip2/release/my_module.wasm" --out "$target/guide.rcm"
