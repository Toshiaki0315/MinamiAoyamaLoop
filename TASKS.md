# TASKS.md - 開発タスクリスト (南青山ループ)

## Phase 1: プロジェクト基盤 & `fm` 連携
- [x] Tauri v2 + TypeScript + Rust プロジェクトの初期化
- [x] `Makefile` (`dev`, `test`, `app`, `dmg`) の整備
- [x] `fm` コマンド呼び出し用の Rust トレイト (`LlmClient`) と実機ラッパーの実装
- [x] テスト用モック `MockLlmClient` の実装とユニットテスト

## Phase 2: ゲームエンジン (Rust / TDD)
- [x] データ構造定義 (`Room`, `Item`, `PlayerState`, `GameWorld`)
- [x] 毎回異なるマップ・アイテム・脱出条件を生成するジェネレーターの実装（シード値対応）
- [x] コマンド意図解釈用 JSON スキーマ定義 (`action`, `target`, `item`)
- [x] ターン進行・ゲームオーバー・クリア判定ロジックの実装

## Phase 3: チャットツール風 GUI (TypeScript)
- [x] チャットツール風レイアウト構築（メインのタイムライン＋サイドバー/ヘッダーのステータス・所持品表示）
- [x] メッセージバブルの実装（GMの描写、プレイヤーの入力、システム通知の視覚的区別）
- [x] チャット入力バーの実装（Enter送信、送信中ローディング表示、履歴参照）
- [x] Tauri IPC (`invoke`) 経由でのゲーム状態同期

## Phase 4: 仕上げ & 配布準備
- [ ] エラーハンドリング（`fm` コマンド未起動・タイムアウト時のフォールバック）
  - [x] Rust 側: 未インストール/規約未同意/タイムアウト/不正JSON時にキーワード解析＋定型文へフォールバック
  - [ ] 実機 `fm` での動作確認（`sudo fm license` 同意後）。`--schema` が受け付けるスキーマ形式の確認・調整
  - [ ] プロンプト調整（描写の長さ・トーン、意図解釈の精度）
- [x] アドホック署名付き `.app` / `.dmg` ビルド確認
  - [x] `make app`: release ビルド・アドホック署名・`codesign --verify --deep --strict` 通過（arm64 / 最低 OS 27.0）
  - [x] macOS 27 の dyld が strip 済み proc-macro を拒否する問題を回避（`[profile.release.build-override] strip = "none"`）
  - [x] `make dmg`: `diskutil image create from`（ULFO）で作成、`/Applications` へのリンク付き、dmg 内アプリの署名検証済み
  - [x] Tauri の bundle 対象を `app` のみにし、未再署名の Tauri 版 dmg を生成しないよう変更
  - [ ] ビルドした `.app` のウィンドウ表示・ゲーム開始の目視確認（プロセス起動のみ確認済み）
- [ ] `README.md` の最終更新とスクリーンショット追加
  - [x] dmg のインストール手順と Gatekeeper（「このまま開く」／隔離属性の削除）の手順を記載
  - [ ] macOS 27 実機で Gatekeeper の画面表記を確認
  - [ ] スクリーンショットの追加
