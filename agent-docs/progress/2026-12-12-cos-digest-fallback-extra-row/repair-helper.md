---
title: cos-digest-extra-row repair-helper — 通常と再現の digest pass を共通化
tasks: [01M9Q05K5Q1KA7AXK6CQ4RQ011]
status: done
updated: 2026-12-13
---
# cos-digest-extra-row repair-helper — 通常と再現の digest pass を共通化

## 実装前 brief

1. **根本原因**: 通常試験 `ts_digest_pass` と再現試験向け `ts_digest_pass_on` が generation/mode の設定、run seed、tick/wait、再配送と dispatcher 再生成、world/log の assert、`Pass` 構築を二重に持つ。症状は2つの検査本体の保守ずれのリスクで、再現側は `no re-apply` assertion に通知一覧を加えた診断を持つ。元の余分な inbox 行の原因と修正は `repro.md`・`fix.md` を参照。
2. **責務 owner**: `crates/celeris/tests/script_compare_cos_digest.rs` の試験 helper `ts_digest_pass` / `ts_digest_pass_on`。製品コードは対象外。
3. **既存の再利用先**: Env を受け取り同じ検査を実行する既存 `ts_digest_pass_on`。再現試験、通常試験、`world`・`log`・`notices` helper と現行 assertion を使う。
4. **選択肢**: (a) 再現 Env の都合で二重実装を維持、(b) 通常 helper が `env()` を作って `ts_digest_pass_on` に委譲。目的の重複解消を満たす (b) を採用する。assert と検査順序は既存の共通側を維持する。
5. **追加状態・分岐・fallback・port**: 無し。既存の dispatcher 再生成分岐と timeout 再試行はそのまま保持する。
6. **撤去対象**: `ts_digest_pass` にある検査本体の複製だけを除去する。API、設定、試験、挙動の撤去は無し。
7. **不変条件**: 既存 assert・比較・2回の追加 tick・timeout・再試行・注入条件・修正済み config を変えず、通知一覧と再起動診断を共通 helper で保持する。新規試験は加えず既存 binary 全件で確認する。

機械的な委譲以外の設計判断および製品変更は不要と判断した。必要と判明した場合は実装を止め replan を申告する。


完了日: 2026-12-13

## 変更
- `phase 2: cos-digest-extra-row 共通 helper へ統合` — 通常 `ts_digest_pass` は `env()` を生成して `ts_digest_pass_on` に委譲する薄い wrapper になった。generation/mode、seed、tick/wait、2回の追加 tick、dispatcher 再生成、world/log の assertion と `Pass` 構築は共通側一か所にある。通知一覧と再起動診断を維持した。
- `repro.md` の記述を当時の実装経緯と明示し、親進捗の変更説明も現在の実装と整合させた。製品 code、assert、比較、timeout/再試行、再現条件、試験 config は変更していない。新規試験は追加していない。
- commit 件名: `phase 2: cos-digest-extra-row 共通 helper へ統合`

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail` → exit 0（10 tests run: 10 passed, 0 skipped）。
- `bash scripts/dev/test-affected.sh --list` → exit 0。対象 crate は `celeris celerisctl`。
- `bash scripts/dev/test-affected.sh` → exit 2。repo-health（742 existing findings、new 0・worsened 0）、前段 Python 検査（126 件・8 件、repo-health gate 7 項目）は通過し、bundle も作成した。Rust 試験開始時に `scripts/dev/lib/check-slot.sh:73` が `/run/user/1001/celeris/check-slots/slot-0.lock: Read-only file system` と出して停止。再実行でも同じ exit 2。check-slot の host 環境問題で、Rust の対象試験は開始されなかった。外部ネットワークは使っていない。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` → exit 0（doc links ok、ADR 494 files、progress-index ok）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更 path は指定された試験と関連進捗4件のみ。

## 未解決
- `test-affected.sh` の Rust 検査は check-slot の read-only filesystem により未完了。repo-health / Python 前段と個別 binary は通過した。

## 提案
- なし。
