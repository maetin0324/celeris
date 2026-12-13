---
title: 2 回目以降の release 準備の失敗を受信箱に届ける（delivery-repair を使い切った後）
tasks: [01M9P4WQ5NJXGCDVV1GQE9FHFH]
status: running
updated: 2026-12-13
---
# 2 回目以降の release 準備の失敗を受信箱に届ける

完了日: （未完了。記録更新済み。次の verify unit の検査待ち）

依頼: 人（rmaeda）の決定を運用者が 2026-12-12T22:02:08Z に取り次いだ（chat message 01M9P4EQQXE5XYWBB7AG18R139）。
dagbench（01M9MMY3CPBA17GV9VNYGEXJ36）の 2 回目の release 準備の失敗が部署への message だけで止まり、
同じ commit を含む後の release が 22:01Z に昇格するまで誰も対応しなかった件。

## 決めたこと（ADR）

ADR: [agent-docs/adr/2026-12-12-delivery-prepare-failure-inbox.md](../adr/2026-12-12-delivery-prepare-failure-inbox.md)。
材料: [facts.md](2026-12-12-delivery-prepare-failure-inbox/facts.md)（file:行 付きの分岐と既存の口）。
ADR-0051・ADR-0133 の末尾に『> 付記（2026-12-12）』を足して ADR へ link した。

要点:
- 事実: dagbench の 2 回目と replay 1（01M9MYR72RHTQ1G7PB47G7BBNR）の違いは、task に system の `[delivery-repair]` comment が
  既にあったかだけ（`crates/celeris/src/delivery.rs:935-949` の条件）。どちらの gate の失敗も分類に当たらない。
  rereview は head が既に main にあるため `prepare` の NoCommits で止まり、準備に戻らない（`crates/task-ops/src/delivery.rs:363-379`）。
  daemon の log と rereview の本物の実行は未確認。
- 届け先: 受信箱の新しい kind `delivery_prepare_failed`。`InboxKind::ALL` に入れ、既存の CoS の一次対応（`cos_inbox_items`）に乗せる。人に直送しない。
- 項目の形: 状態の正本は配送の行の欄 `prepare_failure {head, release, at, closed}`。受信箱の項目はそこから導く。
  events `DeliveryPrepareFailed`・`DeliveryPrepareFailureClosed` は同じ transaction で積む監査の写し。id は `delivery_prepare_failed-<task>-<release>`。
- 選択肢: `wait_release`（後の release に任せる、推奨）と `close`（閉じる、note 必須）。どちらも新しい API
  `POST /api/v1/tasks/{id}/delivery/prepare-failure/close` に写す。「準備をやり直す」は置かない（既存の口で戻れず、古い head の release は main より古くなる）。
- 閉じる条件: 配送の行が Blocked を出た（行の置き換えから導く）、同じ commit を含む release が昇格した（`releases::scan` の `promoted_at` と
  `git merge-base --is-ancestor <head> <sha12>`。notification の早期 return より前で見る）、人か CoS が閉じた。
- 重複の抑え: 欄は `notification` と同じ CAS の書き込みで立てる。以後は早期 return に当たる。行は task ごとに 1 つ。
- 変えないこと: 1 回目の差し戻し（分類・局所修復・`[delivery-repair]` の Reopen）、Ready の通知、部署の message、通知 `delivery`、gate の中身。
- 試験: 接頭辞 `prepare_failure_inbox_`、新しい file `crates/celeris/src/delivery/prepare_failure_inbox_tests.rs`。
  `prepare_failure_inbox_first_failure_reopens_without_an_item`・`prepare_failure_inbox_second_failure_opens_one_item_per_head`・
  `prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it`。2 つ目は新しい型を使わずに書き、直す前の commit で落ちることを示す。

## 変更
- `prepare-inbox adr: 配送の差し戻しの分岐と受信箱の既存の口を file:行 付きで facts.md に記録する` — WU facts。コードは変えていない。
- `prepare-inbox adr: 2 回目以降の release 準備の失敗の届け先・項目の形・閉じる条件を ADR に決める` — WU adr。ADR、ADR-0051・ADR-0133 の付記、この進捗。コードは変えていない。
- `prepare-inbox adr: 進捗に提出時の HEAD の検査結果を書く` — この節の検査結果。

## 実装前 brief（記録作業）
1. 根本原因: 親進捗に ADR 時点の計画が残り、実装結果・再現証拠・昇格後の確認条件が反映されていない。
2. 責務 owner: `docs/architecture-map.md` の配送 owner `celeris::delivery::advance`。この unit は実装せず進捗だけを更新する。
3. 既存の再利用先: ADR と同名 progress dir の repro/model/close/inbox/daemon/land を出典として参照する。
4. 選択肢: 既存記録をリンクする。存在しない `fix.md` は作らず、daemon が実装した記録を参照する。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 古い「実装は後続」など、統合済み実装と矛盾する未解決記述。
7. 不変条件: 初回の差し戻し・Ready・release gate の中身を変えない。これは daemon の52件の配送試験と進捗の仕様照合で記録する。

## 実装結果

- 依頼元は、人（rmaeda）の決定を運用者が 2026-12-12T22:02:08Z に取り次いだ chat message `01M9P4EQQXE5XYWBB7AG18R139`。
- 設計判断は [ADR 2026-12-12-delivery-prepare-failure-inbox](../adr/2026-12-12-delivery-prepare-failure-inbox.md)。状態の正本を delivery JSON の `prepare_failure` とし、`delivery_prepare_failed` を配送行から導出、CoS の一次対応へ渡す。
- 再現は [repro.md](2026-12-12-delivery-prepare-failure-inbox/repro.md): `prepare-inbox repro: add regression tests for repeated prepare failures` の時点で
  `prepare_failure_inbox_second_failure_opens_one_item_per_head` と
  `prepare_failure_inbox_later_promoted_release_containing_the_head_closes_it` が各 exit 100、初回差し戻しの
  `prepare_failure_inbox_first_failure_reopens_without_an_item` は exit 0。
- 修正は [model.md](2026-12-12-delivery-prepare-failure-inbox/model.md)、[close.md](2026-12-12-delivery-prepare-failure-inbox/close.md)、
  [inbox.md](2026-12-12-delivery-prepare-failure-inbox/inbox.md)、[daemon.md](2026-12-12-delivery-prepare-failure-inbox/daemon.md) に記録した。
  daemon は再失敗を notification と同じ CAS で記録し、同じ head を含む昇格済み release を検出して閉じる。
  `fix.md` は無く、作成していない。
- [daemon.md](2026-12-12-delivery-prepare-failure-inbox/daemon.md) の提出時検査では `cargo nextest run -p celeris -E 'test(delivery::)'` が52件通過し、
  初回 Reopen・再失敗・Ready の既存試験を含む。再現3件も通過した。
- 実装 commit の件名: `prepare-inbox model: add prepare failure state and atomic audit events`、
  `prepare-inbox close: unify prepare failure close operations`、`prepare-inbox inbox: derive prepare failure items and delegate answers`、
  `prepare-inbox daemon: record prepare failures and close after promotion`、
  `prepare-inbox daemon: extract delivery result notification from advance`。
- 変更していないもの: 1回目の差し戻し（`[delivery-repair]` と局所修復）、Ready の通知・分岐、release gate の中身。
  根拠は ADR §7 と daemon.md の52件通過記録。release gate の対象・合否は変更していない。

## 本番への移行

- DB migration: 不要。`deliveries` は既存の `json` 列に `prepare_failure` を保存し、events は既存表へ追記する（[ADR §3](../adr/2026-12-12-delivery-prepare-failure-inbox.md)）。
- config: 変更なし。本番 DB/config の変更、release script の実行、昇格は行っていない。
- 次の再失敗で確認すること: この head を含む release が未昇格の間、`GET /api/v1/inbox/items?kind=delivery_prepare_failed` に対象 id
  `delivery_prepare_failed-<task>-<release>` が1件現れ、CoS の一次対応にも入ること。読み取り専用 SQL では
  `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "select source_kind,source_key,state from cos_inbox_items where source_kind='delivery_prepare_failed'"`
  で対象 `source_key` の行が1件あることを照合する。API の条件と kind は [inbox-notifications.md](../../docs/api/v1/inbox-notifications.md)、
  テーブルの JSON 列は [migration 0020](../../crates/task-core/migrations/0020_deliveries.sql) を参照。
- 同じ head を含む release の昇格後: `GET /api/v1/inbox/items?kind=delivery_prepare_failed` から対象項目が消え、
  `sqlite3 "file:/local/celeris/data/db/celeris.sqlite3?mode=ro" "select json_extract(json,'$.prepare_failure.closed.reason') from deliveries where task_id='<task>'"`
  が `promoted` を返すことを確認する。これは同一の昇格後の状態を示す確認で、再失敗直後の出現確認とは別に行う。

## 未解決

- この unit の提出時検査が完了するまでは、この task の status は `running`。次の verify unit が検査結果を追記し、完了判定を行う。
- 本番昇格後の実データ確認は未実施。昇格は人の操作であり、この作業では行わない。
- daemon の log を使った過去の分岐確認と rereview の実 daemon 実行は未確認（ADR §1.2–1.3）。実装と今回の決定的な試験結果とは区別して残す。

### land の提出検査と確認項目

- 受け入れ条件 0: `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh --list` → exit 0。全差分の対象一覧に celeris と celerisctl のほか、task-api / task-core / task-ops 由来の web typecheck+unit、ts-verify が含まれた。
- 受け入れ条件 0: `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 2。Rust・repo-health、web typecheck、Vitest 108 file / 777 tests、gateway Node 110 tests は通過。offline pnpm install は `magic-string@1.4.1` の tarball 不在で失敗したが、prefer-offline install は成功。末尾の `test-ts-verify.sh` が `/local/celeris/data/scratch/script-runner-cache/...lock` の作成で `Read-only file system` となった。環境の scratch 権限が原因と記録し、この WorkUnit ではコードを変更しない。
- 受け入れ条件 0: `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（vendored deno_core の deprecated `TcpStream::set_linger` warning あり）。
- 受け入れ条件 0: `cargo fmt --all -- --check` → exit 0。
- 受け入れ条件 0: `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`（495 files）、`sh scripts/dev/progress-index.sh --check` → すべて exit 0。
- 受け入れ条件 1: `repro.md` に直す前の commit 件名 `prepare-inbox repro: add regression tests for repeated prepare failures` と、2 回目・昇格の再現試験の exit 100 を記録済み。初回の差し戻し試験は exit 0。
- 受け入れ条件 1・4: DB migration と config 変更は無い。昇格後に `GET /api/v1/inbox/items` の `delivery_prepare_failed` が 1 件、`cos_inbox_items` の同 source_kind が 1 件あることを確認する。同じ commit を含む release の昇格後は `prepare_failure.closed.reason=promoted` となって項目が消えること、前の release に戻すと開いた項目が消えることを確認する。本番操作は実行していない。
- land の詳細記録: [land.md](2026-12-12-delivery-prepare-failure-inbox/land.md)。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
変えたのは agent-docs/ の文書だけ。
- `bash scripts/dev/test-affected.sh` → exit 0（2 分 1 秒。repo-health mode=doc-only、verdict=pass、new=0・worsened=0。「試験対象の変更なし」で crate の試験は走らない）
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（2 分 33 秒。警告は依存 crate deno_core の 1 件だけ）
- `cargo fmt --all -- --check` → exit 0（出力 0 行）
- `sh scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/progress-index.sh --check` → いずれも exit 0
- ADR の語の検査（届け先・選択肢・閉じる・重複・昇格・prepare_failure_inbox_ の grep）→ exit 0
- `git diff --quiet $CELERIS_WU_BASE -- crates/ web/ docs/` → exit 0（差分なし）
- 検査の時点で main は基準より 9 commit 先にあったが、ADR が引いた file（delivery.rs・inbox.rs・human_inbox.rs・task-ops delivery.rs・comment.rs・task-core delivery.rs・inbox_notifications.rs・triage.rs・releases.rs・ADR-0051・ADR-0133）はどれも変えていない（`git diff --stat HEAD...main -- <file>` が 0 行）

## 未解決
- 「準備をやり直す」API と `gate.json` 読み先の提案は ADR で未採用。必要性が生じた場合に別途判断する。
- `release` の無い Blocked が部署 message だけで止まる経路は未調査で、今回の変更範囲外。

## 提案
- 「準備をやり直す」の API: head が既定ブランチの先端のときだけ同じ head の準備をやり直す形なら、古い release を作らずに済む。
  tick に前回の `result.json` の退避と Preparing への遷移の分岐が要る。要るなら別の task にする。
- `gate.json` の読み先と「準備をやり直す」操作は別 task で判断する。前者を変える場合は初回差し戻しの挙動への影響を先に設計する。

## 本 WorkUnit の提出検査（status は running、次の verify unit 待ち）

- 基準は `git merge-base HEAD main`。`git log --oneline HEAD..main | wc -l` は 52 行。
- `bash scripts/dev/test-affected.sh --list` → exit 0（出力なし）。
- `bash scripts/dev/test-affected.sh` → exit 0。repo-health pass（new=0・worsened=0）、126件と8件の健全性試験成功、「試験対象の変更なし（docs のみ等）」で crate 試験なし。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1分46秒）。vendored deno_core の `TcpStream::set_linger` deprecated warning 1件。
- `cargo fmt --all -- --check` → exit 0（出力なし）。
- `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`（495 files）、`sh scripts/dev/progress-index.sh --check` → すべて exit 0。
- `git diff --check` と `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更対象はこの進捗 file のみ。
