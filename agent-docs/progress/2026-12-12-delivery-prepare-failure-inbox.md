---
title: 2 回目以降の release 準備の失敗を受信箱に届ける（delivery-repair を使い切った後）
tasks: [01M9P4WQ5NJXGCDVV1GQE9FHFH]
status: done
updated: 2026-12-13
---
# 2 回目以降の release 準備の失敗を受信箱に届ける

完了日: 2026-12-13

依頼元: 人（rmaeda）の決定を運用者が 2026-12-12T22:02:08Z に取り次いだ chat message `01M9P4EQQXE5XYWBB7AG18R139`。dagbench（`01M9MMY3CPBA17GV9VNYGEXJ36`）の再失敗が部署への message だけで止まり、同じ commit を含む後続 release の昇格まで対応されなかった事象を受けた。

## 変更

- `prepare-inbox closeout: 進捗の完了状態と提出時検査を記録` — 本進捗だけを更新し、コード・本番環境は変更していない。

## 設計

設計判断は [ADR 2026-12-12-delivery-prepare-failure-inbox](../adr/2026-12-12-delivery-prepare-failure-inbox.md)。調査材料は [facts.md](2026-12-12-delivery-prepare-failure-inbox/facts.md)。ADR-0051 と ADR-0133 にもこの ADR への付記がある。

ADR では、配送行の `prepare_failure` を状態の正本とし、未閉鎖の失敗から `delivery_prepare_failed` 項目を導出して CoS の一次対応へ渡すと決めた。回答は `wait_release` または note 必須の `close`。閉鎖条件は同じ commit を含む release の昇格、配送行の置き換え、人または CoS による明示的な閉鎖。重複は通知と同じ CAS による状態更新で抑える。

## 実装と証拠

再現試験の記録は [repro.md](2026-12-12-delivery-prepare-failure-inbox/repro.md)。直す前の `prepare-inbox repro: add regression tests for repeated prepare failures` で、`prepare_failure_inbox_second_failure_opens_one_item_per_head` と `prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it` はそれぞれ exit 100。初回差し戻しの `prepare_failure_inbox_first_failure_reopens_without_an_item` は exit 0 だった。

修正の記録は [model.md](2026-12-12-delivery-prepare-failure-inbox/model.md)、[close.md](2026-12-12-delivery-prepare-failure-inbox/close.md)、[inbox.md](2026-12-12-delivery-prepare-failure-inbox/inbox.md)、[daemon.md](2026-12-12-delivery-prepare-failure-inbox/daemon.md)。daemon は再失敗を notification と同じ CAS で記録し、同じ head を含む昇格済み release を検出して閉じる。存在しない `fix.md` は作成していない。

実装 commit の件名:

- `prepare-inbox model: add prepare failure state and atomic audit events`
- `prepare-inbox close: unify prepare failure close operations`
- `prepare-inbox inbox: derive prepare failure items and delegate answers`
- `prepare-inbox daemon: record prepare failures and close after promotion`
- `prepare-inbox daemon: extract delivery result notification from advance`

[daemon.md](2026-12-12-delivery-prepare-failure-inbox/daemon.md) では提出時の `cargo nextest run -p celeris -E 'test(delivery::)'` が 52 passed、再現試験3件も通過したと記録されている。1回目の `[delivery-repair]` による差し戻し、Ready の通知・分岐、部署への message、release gate の対象と合否は変更していない（ADR §7、daemon.md の既存試験結果）。

## 本番への移行

DB migration は不要。`prepare_failure` は既存 `deliveries` の JSON 列に保存し、event は既存の表へ追記する（[ADR §3・9](../adr/2026-12-12-delivery-prepare-failure-inbox.md)）。本番 config の変更はない。本番 DB/config の書き換え、release script の実行、昇格は行っていない。

人が GUI のリリース画面で対象 release を昇格した後、次を確認する。

1. 次の再失敗で、同じ head を含む release が未昇格の間に `GET /api/v1/inbox/items?kind=delivery_prepare_failed` が対象 `delivery_prepare_failed-<task>-<release>` を1件返すこと。CoS の一次対応にも同じ項目が入り、読み取り専用照合で `cos_inbox_items` の `source_kind='delivery_prepare_failed'`、対象 `source_key` の行が1件あることを確認する。API の kind と一覧は [inbox-notifications.md](../../docs/api/v1/inbox-notifications.md) を参照。
2. その後、同じ commit を含む release を昇格し、項目が一覧から消えること、および対象 `deliveries` 行の `prepare_failure.closed.reason` が `promoted` となることを確認する。DB 確認には読み取り専用接続を使う。例: `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "select json_extract(json,'$.prepare_failure.closed.reason') from deliveries where task_id='<task>'"`。昇格済み release と head の包含関係は ADR §5 の条件に従う。

## 未解決

- 本番昇格後の実データ確認は未実施。人による昇格後、上記手順で確認する。
- 過去の daemon log と rereview の実 daemon 実行は未確認（ADR §1.2–1.3）。決定的な試験結果とは区別する。
- 「準備をやり直す」API と `gate.json` の読み先は未採用の提案であり、今回の完了条件ではない。
- release が無い Blocked の経路は未調査で、今回の範囲外。

## 提案

「準備をやり直す」操作または `gate.json` の読み先変更が必要になった場合は、初回差し戻しへの影響を設計した上で別 task として判断する。

## 以前の検査記録

[land.md](2026-12-12-delivery-prepare-failure-inbox/land.md) は以前の段階で `test-affected.sh` exit 2 を記録している。Rust・repo-health、web typecheck、Vitest 108 files / 777 tests、gateway Node 110 tests は通過したが、最後の `test-ts-verify.sh` が共有 scratch 上の lock 作成で `Read-only file system` となった。これは今回の WorkUnit の検査とは別の過去結果であり、履歴として保持する。

## 今回の提出検査（提出時の HEAD）

WorkUnit の基準は `$CELERIS_WU_BASE`。task 全体の基準は `git merge-base HEAD main`。`git log --oneline HEAD..main | wc -l` は 52 行。

- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。この進捗 file のみ。
- `bash scripts/dev/test-affected.sh --list` → exit 0。docs-only のため crate の対象試験なし。
- `bash scripts/dev/test-affected.sh` → exit 0。repo-health verdict=pass、new=0・worsened=0。健全性試験 126 件と 8 件が成功し、repo-health gate の全確認が通過。crate 試験対象なし。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1分25秒）。依存 vendored `deno_core` の deprecated `TcpStream::set_linger` warning が1件。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- 進捗への結果記録後に再実行した `sh scripts/dev/check-doc-links.sh` → exit 0（ok）、`sh scripts/dev/check-adr-numbers.sh` → exit 0（495 files）、`sh scripts/dev/progress-index.sh --check` → exit 0（ok）。
