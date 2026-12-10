default:
    @just --list

# Run flock against the agents on this machine
run *args:
    cargo run -- {{args}}

# Run flock on fictional sessions
demo:
    cargo run --features demo-support --example demo

build:
    cargo build --release

test:
    cargo test --locked --all-features

fmt:
    cargo fmt

lint:
    cargo fmt --check
    cargo clippy --locked --all-targets --all-features -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps

# Apply the formatter and clippy's automatic fixes
fix:
    cargo fmt
    cargo clippy --locked --fix --allow-dirty --allow-staged --all-targets --all-features

# Everything CI runs
check: lint test

# Fail when line coverage drops below the floor; needs cargo-llvm-cov
coverage:
    cargo llvm-cov --locked --all-features --summary-only --ignore-filename-regex 'demo|main\.rs' --fail-under-lines 93

install:
    cargo install --path .

# Re-record the README screenshots from the demo; needs vhs
screenshots:
    cargo build --features demo-support --example demo
    vhs assets/screenshots.tape
