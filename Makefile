.PHONY: ready test
ready: test

test:
	cargo test --release --locked
