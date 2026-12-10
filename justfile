default: verify

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings

test:
    cargo test --locked --workspace

# wasm32-wasip1 has std; thumbv6m-none-eabi has none, so it proves the core is no_std + alloc.
targets:
    cargo build --locked --target wasm32-wasip1 -p micro-vm -p micro-value
    cargo build --locked --target thumbv6m-none-eabi -p micro-vm -p micro-value

doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace --document-private-items

verify: fmt-check lint test targets doc
