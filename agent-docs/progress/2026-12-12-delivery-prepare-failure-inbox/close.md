---
title: 準備の失敗を閉じる操作の入口
tasks: [01M9PMAQCTYVK24RWNT3XW2TKF]
status: done
updated: 2026-12-13
---
# 準備の失敗を閉じる操作の入口

完了日: 2026-12-13

## 実装前 brief

1. 根本原因: 準備失敗を閉じる共通操作がなく、配送の CAS と event・human_epoch・CoS の監査を一緒に確定する入口が無い。
2. owner: `docs/architecture-map.md` の配送（task-ops::delivery）と API / CoS の操作。OpWrites が付随書き込みの transaction を所有する。
3. 再利用先: delivery_save_with_events・delivery_save_tx・open_prepare_failure、PlainWrites / WritesAlso、HumanEpoch、OperationAudit::apply_checked。
4. 選択肢: HTTP と CoS の検証を別に実装せず、task-ops の準備関数を共有する。設計は ADR 2026-12-12 の「付記（閉じる操作の入口）」に記録した。
5. 新しい状態・分岐: 指定された close の理由と CAS の競合判定。fallback・port は無し。
6. 撤去対象: 無し。未実装の入口を追加する。ADR の元の head 本文案は付記で release の path に確定した。
7. 不変条件: 配送が開いている done の task と release の一致だけを受け付け、CAS の負けでは event と also を呼ばない。Human の epoch・CoS の監査は配送/event と同じ transaction。events は追記のみ。本番の DB・config に触れない。

## 変更

- commit 件名: `prepare-inbox close: unify prepare failure close operations`
- OpWrites に配送の CAS と event の口を追加。task-ops は transaction 外で読み、閉じる行と event を準備する。
- 通常 API と CoS に閉じる操作を登録し、API・ADR・operator 文書と生成型を揃えた。
- 既存試験は変更しない。新規試験は、既存の配送/API 試験に無い閉じる操作の競合・拒否・主体・原子性を検査する。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- `cargo test -p task-ops --lib prepare_failure_inbox_` → exit 0、6 passed。
- `cargo test -p task-api --test prepare_failure_inbox` → exit 0、3 passed。
- `UPDATE_SCHEMA=1 cargo test -p task-api --lib schema::tests::committed_schema_matches_generated` → exit 0、1 passed。
- `node web/scripts/gen-types.mjs` → exit 0（pnpm gen:types と同じ生成入口）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0（差分無し）。
- `cargo test -p task-api --lib cos::ops::tests` → exit 0、既存4試験成功。試験本文は変更無し。
- `pnpm -C web gen:types` → exit 0。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/progress-index.sh --check` → 各 exit 0。
- `bash scripts/dev/test-affected.sh` → exit 100。nextest は7348件中7346 passed、2 failed、33 skipped（778.076秒）。失敗は先行 repro の下記2件だけ。doc test は nextest で止まったため未実行。後続 inbox / daemon の統合後に land unit で再検査する。
- 同コマンドの health は pass（新規0・悪化0）、検査器の126件・8件も成功。bundle の作成と host 検査枠0/2の取得に成功した。
- sandbox 内での同コマンドは host の check-slot lock が read-only のため exit 2 で止まった。検査枠を迂回せず require_escalated で再実行した結果が上記。
- web の型検査・unit は再実行でも成功（vitest 777件、node 110件）。

## 受け入れ条件ごとの確認

- 0・3: OpWrites の配送 CAS が true のときだけ events と also を同じ transaction に書く。閉じる検証の get / delivery_get は transaction の外。CAS の負けと also の失敗の試験で副作用が残らないことを確認した。
- 1: task-ops の6試験で、未開設・head 不一致・Ready・done 以外・release 違い・CAS の負けを拒否し、空白の note を拒否、成功は event 1件になることを確認した。
- 2・4: API の3試験で200・409・400、token の by、Human +1 / Operator 0 / CoS 0、拒否で closed/event を書かないことを確認した。監査書き込みを trigger で失敗させたとき500となり配送/event が rollback することも確認した。
- 5: ALLOWED・dispatch・API 文書・ADR tasks 表・operator の操作表を更新。既存 registry 4試験は本文変更無しで成功した。
- 6: controller ADR 付記A1の9と配送ADRの付記、当ファイルを更新。文書リンク・ADR・進捗の検査は成功した。
- 禁止範囲: `$CELERIS_WU_BASE` との `git diff --exit-code` で受信箱3 file・cos/operations.rs・crates/celeris の差分0、exit 0。`sh "$CELERIS_WU_SCOPE_PATHS"` の17 path は担当範囲内。

## 本番への移行

DB migration・config の変更は無し。本番操作は行っていない。昇格後は、後続 unit が作る準備失敗項目を人または CoS が閉じ、配送の closed と event が同時に記録されることを確認する。項目の出方・自動昇格での閉じ方は inbox / daemon unit の担当。

## 未解決

先行 repro の celeris の2試験（`prepare_failure_inbox_second_failure_opens_one_item_per_head`・`prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it`）が受信箱の項目0件で失敗している。inbox / daemon unit は未統合で、この unit の禁止範囲なので変更しない。終了時の scratch 掃除で own-eval の Permission denied も出た。本番・共有 scratch の権限は変更していない。初回の health は循環依存の拡大と schema root の field 数の増加を検出した。handler を既存の handlers 配下に置き、schema の配送型を flatten した小さな型にまとめて修正した。

## 提案

無し。
