# 南青山ループ (Minami-Aoyama Loop)

macOS 27 のオンデバイス LLM (`fm` コマンド) を活用した、1980年代レトロ・コマンド入力式（南青山アドベンチャー風）× ローグライク・テキストアドベンチャーゲームです。

- **Repository**: https://github.com/Toshiaki0315/MinamiAoyamaLoop.git

## 技術スタック
- **ターゲット**: macOS 27 (Apple Silicon)
- **フレームワーク**: Tauri v2
- **バックエンド**: Rust (ゲームエンジン、状態管理、マップ・アイテム生成、`fm` コマンド連携)
- **フロントエンド**: TypeScript (チャットツール風GUI、メッセージバブル、ステータス・所持品パネル)
- **AI連携**: macOS 27 標準 `fm` CLI (`fm respond` / `fm schema` / `fm serve`)
- **開発プロセス**: TDD + AI駆動開発 (Claude Code)
- **配布・署名**: アドホック証明書 (`codesign --sign -`)

## 開発コマンド (Makefile)
```bash
make dev    # 開発サーバー起動 (Tauri dev)
make test   # Rust & TypeScript のユニットテスト実行
make app    # macOS アプリケーション (.app) のビルド＆アドホック署名
make dmg    # 配布用ディスクイメージ (.dmg) の作成
```

## ドキュメント
- `CLAUDE.md`: Claude Code 向けの設計ルール・TDD規約
- `TASKS.md`: 開発フェーズとタスク一覧
- `docs/adr/`: アーキテクチャ決定記録 (ADR)

## 事前準備
- Rust (stable) / Node.js / Xcode Command Line Tools
- `fm` の利用規約への同意（マシン全体で1回）:
  ```bash
  sudo fm license
  ```
  未同意・未インストールの場合でも、ゲームは **簡易モード**（キーワード解析＋定型文の描写）で遊べます。

```bash
npm install
make test       # Rust + TypeScript のユニットテスト
make test-live  # 実機の fm を呼ぶテスト（規約同意が必要）
make lint       # clippy + tsc
make coverage   # Rust のカバレッジ (cargo-llvm-cov)
make dev        # アプリを起動
```

## 遊び方
- 起動するたびにシード値から 5〜6 部屋のマップ・アイテム配置・脱出条件が生成されます（ジェネレーターがクリア可能性と手数の余裕を検証済み）。
- 「つくえを しらべる」「北へ行く」「かぎを とびらに つかう」「持ち物」のように自由に入力します。
- 移動・調べる・取る・使うは 1 ターン消費。ターン切れや罠でゲームオーバーです。
- サイドバーの **近傍マップ** に、現在地を中心とした 3×3 の範囲が表示されます。訪れた部屋は名前と通路、通路の先にある未踏の部屋は「？」で示されます。
- ゴールできなかったときは、最短手順の **模範解答** が表示され、「同じマップで再挑戦」ですぐにやり直せます。

## ソース構成
| パス | 役割 |
| --- | --- |
| `src-tauri/src/llm/` | `LlmClient` トレイト、`fm respond` ラッパー (`FmClient`)、`MockLlmClient` |
| `src-tauri/src/game/` | ワールドモデル、シード付き乱数、ジェネレーター、BFS ソルバー、コマンド解析、ルールエンジン |
| `src-tauri/src/session/` | 意図解釈 (LLM + フォールバック)、ナレーション、`GameSession` |
| `src-tauri/src/app_state.rs`, `lib.rs` | Tauri IPC コマンド (`new_game` / `submit_command` / `get_state`) |
| `src/` | チャット風 GUI (TypeScript, Vitest) |

## 配布版 (.dmg) のインストール
動作環境: macOS 27 以降 / Apple Silicon

1. `MinamiAoyamaLoop.dmg` をダブルクリックして開きます。
2. 表示されたウィンドウで `MinamiAoyamaLoop.app` を `Applications` フォルダへドラッグします。
3. Finder のサイドバーでディスクイメージを取り出します。

配布用 dmg は `make dmg` でリポジトリ直下に作成されます。

### 初回起動時の警告 (Gatekeeper)
このアプリは Apple の公証 (Notarization) を受けていないアドホック署名のため、インターネットからダウンロードした dmg で初回起動すると「開けません」という警告が表示されます。次のどちらかの方法で許可してください（許可は初回のみ必要です）。

**方法 1: システム設定から許可する（推奨）**
1. アプリを一度ダブルクリックし、警告が出たら「完了」で閉じます。
2. 「システム設定」→「プライバシーとセキュリティ」を開き、下部の「セキュリティ」欄にある「"MinamiAoyamaLoop"は開けませんでした」の横の「このまま開く」をクリックします。
3. 確認ダイアログで「このまま開く」を選び、ログインパスワードまたは Touch ID で認証します。

> macOS 15 以降では、Finder の右クリック →「開く」では警告を回避できません。

**方法 2: ターミナルで隔離属性を外す**
`Applications` にコピーした後で、ダウンロード時に付く隔離属性 (`com.apple.quarantine`) だけを取り除きます。
```bash
xattr -dr com.apple.quarantine /Applications/MinamiAoyamaLoop.app
```

> 自分でビルドした dmg（ダウンロードしていないもの）には隔離属性が付かないため、警告は表示されません。
