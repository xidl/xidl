set shell := ["bash", "-c"]

go_cache := env("GO_CACHE", "/tmp/xidl-go-cache")
go_path := env("GO_PATH", "/tmp/xidl-go-path")
xidlc_snapshot_version := env("XIDLC_SNAPSHOT_VERSION", "0.0.1")
xidlc_snapshot_hash := env("XIDLC_SNAPSHOT_HASH", "snapshot")
bdd_features := env("BDD_FEATURES", "bdd/features")

# Run all tests
test: test-rust test-go test-typescript test-npm test-bdd

# Initialize typescript codec
init:
    cd ./typescript/xidl-typescript-codec && pnpm install && pnpm build
    cd ./typescript/xidl-typescript-client && pnpm install && pnpm build
    cd ./typescript/xidl-typescript-server && pnpm install && pnpm build

# Test Rust
test-rust: init
    XIDLC_VERSION={{xidlc_snapshot_version}} XIDLC_GIT_HASH={{xidlc_snapshot_hash}} cargo test --all -F transport-all
    # Test CLI and bundled backends explicitly; build-dependency features stay separate.
    cargo test -p xidl-build
    cargo test -p xidl-build --features bundle

# Test Go
test-go: test-go-runtime

# Test TypeScript runtimes
test-typescript: init
    pnpm --dir typescript/xidl-typescript-codec test
    pnpm --dir typescript/xidl-typescript-client test
    pnpm --dir typescript/xidl-typescript-server test

# Test npm wrapper and platform packages
test-npm:
    node --test packages/tests/*.test.mjs

# Test BDD
test-bdd: init
    python3 -m pip install -r bdd/requirements.txt
    python3 -m unittest discover -s bdd/tests
    python3 scripts/check-bdd-shards.py
    python3 -m behave {{bdd_features}}

# Test Go codegen
test-go-codegen:
    GO_CACHE={{go_cache}} GO_PATH={{go_path}} just --justfile golang/justfile test-go-codegen

# Test Go runtime
test-go-runtime:
    GO_CACHE={{go_cache}} GO_PATH={{go_path}} just --justfile golang/justfile test-go-runtime

# Update insta snapshots
test-update:
    INSTA_UPDATE=always XIDLC_VERSION={{xidlc_snapshot_version}} XIDLC_GIT_HASH={{xidlc_snapshot_hash}} just test-rust

# Run all coverage
test-coverage:
    cargo test -p xidl-http -p xidl-parser -p xidl-jsonrpc -p xidl-rust -p xidl-rust-axum --all-features
    just test-xidl-http-coverage
    just test-xidl-parser-coverage
    just test-xidl-jsonrpc-coverage
    just test-xidl-rust-coverage
    just test-xidl-rust-axum-coverage

# Test shared HTTP protocol coverage
test-xidl-http-coverage:
    cargo tarpaulin --manifest-path crates/xidl-http/Cargo.toml --packages xidl-http --include-files "crates/xidl-http/src/*" --fail-under 95 --out Stdout

# Test rust core runtime coverage
test-xidl-rust-coverage:
    cargo tarpaulin --manifest-path crates/xidl-rust/Cargo.toml --packages xidl-rust --include-files "crates/xidl-rust/src/*" --fail-under 95 --out Stdout

# Test rust axum coverage
test-xidl-rust-axum-coverage:
    cargo tarpaulin --manifest-path crates/xidl-rust-axum/Cargo.toml --packages xidl-rust-axum --all-features --include-files "crates/xidl-rust-axum/src/*" --fail-under 80 --out Stdout

# Test parser coverage
test-xidl-parser-coverage:
    cargo tarpaulin --manifest-path xidl-parser/Cargo.toml --packages xidl-parser --all-features --include-files "xidl-parser/src/*" --exclude-files "xidl-parser/src/typed_ast/*" --fail-under 80 --out Stdout

# Test jsonrpc coverage
test-xidl-jsonrpc-coverage:
    cargo tarpaulin --manifest-path crates/xidl-jsonrpc/Cargo.toml --packages xidl-jsonrpc --all-features --include-files "crates/xidl-jsonrpc/src/*" --exclude-files "crates/xidl-jsonrpc/src/transport/io.rs" --fail-under 80 --out Stdout

# Format Jinja templates
fmt-jinja:
    python3 scripts/fmt_jinja.py -i $(find xidlc -type f -name '*.j2' | sort)

# Download release binaries into the npm platform packages
npm-fetch-binaries:
    node packages/scripts/fetch-binaries.mjs

# Publish the npm packages, platform packages first
npm-publish:
    node packages/scripts/publish.mjs

# Start docs dev server
docs-dev:
    pnpm --dir docs start

# Build docs
docs-build:
    pnpm --dir docs build

# Check wasm compilation
check-wasm:
    cargo check -p xidl-rust --target wasm32-unknown-unknown
    cargo check -p xidl-rust-axum --target wasm32-unknown-unknown --no-default-features --features client
