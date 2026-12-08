dep-check:
	cargo deny check

fmt-check:
	cargo fmt --check

lint:
	cargo clippy --locked --all-targets --all-features -- -D warnings

test:
	cargo test --locked --all-features

.PHONY: architecture-check
# shortcut: checks module and crate dependencies, add static analysis if direct std I/O needs enforcement
architecture-check:
	@audit_dir=$$(mktemp -d) && trap 'rm -r -- "$$audit_dir"' EXIT && \
	cd src && printf 'mod model;\n' | rustc --edition=2024 --crate-type=lib \
		--emit=metadata -A dead_code --out-dir "$$audit_dir" -

check: architecture-check dep-check fmt-check lint test

build:
	cargo build --locked --all-features

install:
	cargo install --locked --path .
