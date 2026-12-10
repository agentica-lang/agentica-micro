default: verify

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

check:
    cargo check --locked --workspace --all-targets

lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings

test:
    cargo test --locked --workspace

# wasm32-wasip1 has std; thumbv6m-none-eabi has none, so it proves the core is no_std + alloc.
targets:
    cargo build --locked --target wasm32-wasip1 -p micro-vm
    cargo build --locked --target thumbv6m-none-eabi -p micro-vm

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace

verify: fmt-check check lint test targets doc
