# ADR-0004: 配布形態とアドホック証明書の採用

- **ステータス**: 承認済み
- **日付**: 2026-12-05

## コンテキスト
個人開発およびオープンソース（GitHub Publicリポジトリ）として macOS アプリをビルド・配布する際、Apple Developer Program の有料証明書を使わずに運用したい。

## 決定
ビルド後の `.app` バンドルに対して **アドホック証明書（`codesign --force --deep --sign -`）** を適用し、`Makefile` の `make app` / `make dmg` ターゲットで自動化する。

## 影響・注意点
- Gatekeeper による警告が出る場合があるため、ユーザー向けには `README.md` 等で初回起動時の許可手順（右クリックから開く、または `xattr -cr`）を案内する。
