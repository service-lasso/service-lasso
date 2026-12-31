#!/usr/bin/env bash
# Build the real client without modifying the supplied TUI checkout.
set -euo pipefail
src=$(realpath "${1:?TUI checkout}")
out=$(realpath -m "${2:?temporary output directory}")
mkdir -m 700 "$out"
mkdir "$out/src"
cp "$(dirname "$0")/http-history-client.rs" "$out/src/main.rs"
cp "$src/rust/Cargo.lock" "$out/Cargo.lock"
cat > "$out/Cargo.toml" <<TOML
[package]
name = "http-history-client"
version = "0.1.0"
edition = "2024"
[dependencies]
lasso-core = { path = "$src/rust/crates/lasso-core" }
TOML
: "${CARGO_TARGET_DIR:?set the same absolute Cargo target directory as the gateway build}"
mkdir -p "$CARGO_TARGET_DIR/debug"
rustc --edition=2024 "$(dirname "$0")/http-history-host.rs" -o "$CARGO_TARGET_DIR/debug/http-history-host"
cargo build --offline --manifest-path "$out/Cargo.toml"
