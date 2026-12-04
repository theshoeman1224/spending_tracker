# Task runner: `just <recipe>`. Run `just` to list recipes.

tauri := "ui/node_modules/.bin/tauri"

default:
    @just --list

# Check dependencies, build a release binary and start it (see start.sh --help).
start *ARGS:
    ./start.sh {{ARGS}}

# One-time setup: UI dependencies (Rust crates download on first build).
setup:
    npm --prefix ui install

# Run the desktop app with hot reload.
dev:
    {{tauri}} dev

# Build an installable release bundle (.deb / .AppImage / .rpm on Linux).
build:
    {{tauri}} build

# Run the UI alone in a browser with an in-memory preview backend (nothing is saved).
ui:
    npm --prefix ui run dev -- --open

# Library crates only; works without WebKitGTK installed.
test-core:
    cargo test

# Everything: Rust workspace (incl. Tauri shell) + UI type-check + UI unit tests.
test:
    cargo test --workspace
    npm --prefix ui run check
    npm --prefix ui test

lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
