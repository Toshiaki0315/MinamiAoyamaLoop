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
  - [x] 実機 `fm` で `--schema` の形式確認（JSON Schema をそのまま受理、`enum` も遵守、応答 1〜2 秒）
  - [x] `fm` 出力の癖を補正（`"unknown"` 等のプレースホルダ、無関係な `item`、「入れる」→ take の誤分類）。`make test-live` で実機検証
  - [ ] ビルドした `.app` で `fm` を使った通しプレイ確認（ターン切れ→ゲームオーバーまでは確認済み、脱出までは未確認）
  - [ ] プロンプト調整（描写の長さ・トーン、意図解釈の精度）
    - [x] 導入文: 未実行の行動・事実にない状態変化・方角・問いかけを禁止。禁止語句チェックで1回再生成し、だめなら定型文へフォールバック（実機 24 件中 23 件が初回で合格）
    - [ ] 通常ターンの描写の長さ・トーンの調整
- [x] ゴールできなかったとき（ターン切れ・死亡）に模範解答を表示
  - [x] BFS ソルバーに最短手順の復元 (`shortest_plan`) を追加し、エンジンで再生して脱出できることを検証
  - [x] 開始時のワールドから最短手順を入力可能なコマンド形式で「模範解答」バブルに表示（脱出時は非表示）
- [x] GUI のシード表示が 2^53 を超えると精度落ちする問題（`random_seed` を `Number.MAX_SAFE_INTEGER` 以下の 53 ビットに制限）
- [x] アドホック署名付き `.app` / `.dmg` ビルド確認
  - [x] `make app`: release ビルド・アドホック署名・`codesign --verify --deep --strict` 通過（arm64 / 最低 OS 27.0）
  - [x] macOS 27 の dyld が strip 済み proc-macro を拒否する問題を回避（`[profile.release.build-override] strip = "none"`）
  - [x] `make dmg`: `diskutil image create from`（ULFO）で作成、`/Applications` へのリンク付き、dmg 内アプリの署名検証済み
  - [x] Tauri の bundle 対象を `app` のみにし、未再署名の Tauri 版 dmg を生成しないよう変更
  - [x] ビルドした `.app` のウィンドウ表示・ゲーム開始の目視確認（AI: fm で GM 描写・ターン進行を確認）
- [ ] `README.md` の最終更新とスクリーンショット追加
  - [x] dmg のインストール手順と Gatekeeper（「このまま開く」／隔離属性の削除）の手順を記載
  - [ ] macOS 27 実機で Gatekeeper の画面表記を確認
  - [ ] スクリーンショットの追加
