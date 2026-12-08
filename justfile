default:
    @just --list

# Run flock against the agents on this machine
run *args:
    cargo run -- {{args}}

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
