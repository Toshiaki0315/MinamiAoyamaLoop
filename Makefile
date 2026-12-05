APP_NAME := MinamiAoyamaLoop
BUNDLE_DIR := src-tauri/target/release/bundle/macos
APP_PATH := $(BUNDLE_DIR)/$(APP_NAME).app

.PHONY: dev test lint coverage build app dmg clean

dev:
	npm run tauri dev

test:
	cargo test --manifest-path src-tauri/Cargo.toml
	npm test

lint:
	cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
	npx tsc --noEmit

coverage:
	cargo llvm-cov --manifest-path src-tauri/Cargo.toml --summary-only

build:
	npm run tauri build

app: build
	codesign --force --deep --sign - "$(APP_PATH)"
	@echo "Ad-hoc signed: $(APP_PATH)"

dmg: app
	hdiutil create -volname "$(APP_NAME)" -srcfolder "$(APP_PATH)" -ov -format UDZO "$(APP_NAME).dmg"
	@echo "Created DMG: $(APP_NAME).dmg"

clean:
	cargo clean --manifest-path src-tauri/Cargo.toml
	rm -rf dist $(APP_NAME).dmg
