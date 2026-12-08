default:
    @just --list

# Run flock against the agents on this machine
run *args:
    cargo run -- {{args}}

# Run flock on fictional sessions
demo:
    cargo run --example demo

build:
    cargo build --release

test:
    cargo test

fmt:
    cargo fmt

lint:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings

# Everything CI runs
check: lint test

install:
    cargo install --path .

# Re-record the README screenshots from the demo; needs vhs
screenshots:
    cargo build --example demo
    vhs assets/screenshots.tape
