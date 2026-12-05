APP_NAME := MinamiAoyamaLoop
BUNDLE_DIR := src-tauri/target/release/bundle/macos
APP_PATH := $(BUNDLE_DIR)/$(APP_NAME).app
DMG_STAGING := src-tauri/target/dmg-staging
DMG_PATH := $(APP_NAME).dmg

.PHONY: dev test test-live lint coverage build app dmg clean

dev:
	npm run tauri dev

test:
	cargo test --manifest-path src-tauri/Cargo.toml
	npm test

# 実機の fm を呼ぶテスト（sudo fm license の同意が必要）
test-live:
	cargo test --manifest-path src-tauri/Cargo.toml -- --ignored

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

# 署名済み .app と /Applications へのリンクを並べたフォルダから dmg を作る。
# macOS 27 で非推奨になった hdiutil の代わりに diskutil image を使う。
dmg: app
	rm -rf "$(DMG_STAGING)" "$(DMG_PATH)"
	mkdir -p "$(DMG_STAGING)"
	ditto "$(APP_PATH)" "$(DMG_STAGING)/$(APP_NAME).app"
	ln -s /Applications "$(DMG_STAGING)/Applications"
	diskutil image create from --format ULFO --volumeName "$(APP_NAME)" "$(DMG_STAGING)" "$(DMG_PATH)"
	rm -rf "$(DMG_STAGING)"
	@echo "Created DMG: $(DMG_PATH)"

clean:
	cargo clean --manifest-path src-tauri/Cargo.toml
	rm -rf dist $(DMG_PATH)
