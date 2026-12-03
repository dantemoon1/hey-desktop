.PHONY: build run test check fmt clippy package notices notices-check release-macos publish-release publish-release-dry

build:
	cargo build

run:
	cargo run

test:
	cargo test

check:
	cargo check

fmt:
	cargo fmt --all

clippy:
	cargo clippy --all-targets -- -D warnings

package:
	scripts/package-macos.sh

notices:
	python3 scripts/generate-notices.py

notices-check:
	python3 scripts/generate-notices.py --check

release-macos:
	PROFILE=release REQUIRE_PINNED_CLI=1 CREATE_DMG=1 CREATE_ZIP=1 scripts/package-macos.sh

publish-release:
	scripts/release-local.sh

publish-release-dry:
	DRY_RUN=1 scripts/release-local.sh
