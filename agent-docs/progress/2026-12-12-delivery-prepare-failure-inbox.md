---
title: 2 回目以降の release 準備の失敗を受信箱に届ける（delivery-repair を使い切った後）
tasks: [01M9P4WQ5NJXGCDVV1GQE9FHFH]
status: running
updated: 2026-12-13
---
# 2 回目以降の release 準備の失敗を受信箱に届ける

完了日: （未完了。段 design の ADR まで）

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

## 本番への移行
- DB: migration は要らない。`prepare_failure` は `deliveries.json` の中の欄で、`#[serde(default)]` なので旧い行も読める。
  events は既存の表に追記するだけ。本番 DB への書き込みはしていない（2026-12-12 に `mode=ro` で数えただけ）。
- config: 変更なし。
- 既存の行: 本番の配送の行 593 行のうち、blocked・release あり・notification ありの 52 行には欄が無いので、昇格しても項目は出ない。遡って作らない。
- 昇格の後に確かめること（実装が昇格した後。人か運用者が読み取りだけで行う）:
  1. 次に [delivery-repair] を使い切った task の準備が落ちたとき、`GET /api/v1/inbox/items` に kind `delivery_prepare_failed`、
     id `delivery_prepare_failed-<task>-<release>` の項目が 1 件出る。
  2. `sqlite3 'file:/local/celeris/data/db/celeris.sqlite3?mode=ro' "select state, source_key from cos_inbox_items where source_kind='delivery_prepare_failed'"`
     が同じ id の行を 1 件返す。
  3. 同じ commit を含む release の昇格の後、`select json_extract(json,'$.prepare_failure.closed.reason') from deliveries where task_id='<task>'`
     が `promoted` を返し、受信箱の項目が消える。
- 実装の昇格の後に前の release へ戻すと、旧いバイナリが行を書き直したときに欄が消え、開いていた項目は消える（events は残る）。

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
- 実装（欄・events・受信箱の項目・API・3 つの試験）は後続の段。
- daemon の log による分岐の確認と、rereview を本物の daemon で通した結果は未確認（ADR 1.2・1.3）。
- 提出時の全体検査は `test-ts-verify.sh` の scratch cache lock 作成で exit 2。書き込み可能な cache 配置・権限を用意して再実行する必要がある。コードの修正が必要と判明した場合は repair に回す。

## 提案
- 「準備をやり直す」の API: head が既定ブランチの先端のときだけ同じ head の準備をやり直す形なら、古い release を作らずに済む。
  tick に前回の `result.json` の退避と Preparing への遷移の分岐が要る。要るなら別の task にする。
- `gate.json` の読み先: 落ちた gate は `<releases_dir>/.build/<sha12>/gate.json` に書くが、`advance` は `<releases_dir>/<release>/gate.json`
  を読むので、本番では `cargo-fmt-check` の 1 回目も局所修復に回らない。直すと 1 回目の差し戻しの挙動が変わるので、別の task で決める。
- `release` の無い Blocked（取り込みの中断など）が task done のまま部署の message だけで止まる経路も、同じ問題を持つ可能性がある（未確認）。
