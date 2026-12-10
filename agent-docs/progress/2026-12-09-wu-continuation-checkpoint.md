---
title: 回収した作業単位の continuation の run に、前の run の checkpoint が渡らない不具合を直す
tasks: [01M9E8CT4JFYEM0D89KZ5CB6Y6]
status: done
updated: 2026-12-10
---
# 回収した作業単位の continuation の run に、前の run の checkpoint が渡らない不具合を直す

完了日: 2026-12-10

task 01M9E8CT4JFYEM0D89KZ5CB6Y6。人（rmaeda）の依頼（2026-12-09 20:34Z、operator が取り次ぎ）で、
`agent-docs/progress/2026-12-09-needed-before-hold-paths.md` の「提案」3 を実装する。基準は `git merge-base HEAD main`
（WU は `$CELERIS_WU_BASE`）。

## 根本原因

checkpoint の正本は `runs.checkpoint_json` なのに、直す前は 3 つの読み手が別の材料で checkpoint の有無を決めていた。

- `SqliteStore::recover_work_unit`（`crates/task-core/src/store/execution/work_units.rs`。持ち主の無い running の WU の回収）は、
  unit のどれかの run（replan の前の run も含む）に `checkpoint_json` があれば `needs_continuation` を選んでいた（独自の `EXISTS`）。
- `Dispatcher::work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）は最後の run の checkpoint
  だけを読み（`last.checkpoint.clone()?`）、`continuations == 0` で wait の後でもなければ前置きを作らなかった。
- `credential_resume::requeue_work_unit`（`crates/task-dispatch/src/credential_resume.rs`）は列 `work_units.last_checkpoint_run_id`
  の有無で選んでいた。この列には writer が無く、常に NULL だった。

症状: 回収した run（最後の run）が checkpoint を持たない unit、または `continuations = 0` のまま回収された unit は、
`needs_continuation` に戻っても continuation の run の前置き（`RunContext.continuation`）が空になった。credential の再開は
checkpoint を持つ unit も `ready` に戻し、前置きが空になった。詳細は「## unit repro」の「### 原因（fix の unit への引き継ぎ）」。

## 直した箇所

設計は [ADR 2026-12-09-wu-continuation-checkpoint](../adr/2026-12-09-wu-continuation-checkpoint.md)（D1〜D6）。「現在の窓で
checkpoint を持つ最後の run」を `runs` から導く導出を task-core に 1 つ置き、3 つの読み手がその値を読む。

- task-core の純粋な関数: `crates/task-core/src/execution_plan/scheduling.rs` の `checkpoint_window_start`・
  `last_checkpoint_run_id`・`checkpoint_window`（ADR D2 の窓と D1 の導出値）。
- task-core の store: `crates/task-core/src/store/execution/checkpoint_window.rs`（新規）の `select_work_units`・
  `select_work_unit`（work_units を読む SELECT の唯一の形）と `with_last_checkpoint_run_id`。SELECT が導出値を
  `WorkUnitRow.last_checkpoint_run_id` に入れる。`recover_work_unit` は独自の `EXISTS` を消し、同じ transaction で導出値を読む。
  `runs_for_work_unit` の並びを `started_at, seq` にした。
- 列を消した: migration `crates/task-core/migrations/0128_drop_work_unit_last_checkpoint_run_id.sql`、`SCHEMA_VERSION` 128。
  replan（`crates/task-ops/src/execution.rs`）と replay（`crates/task-ops/src/replay.rs`）の `= None` も消した。
- task-dispatch: `work_unit_continuation_context` は導出値の run の checkpoint を読み、`prior_runs`・`previous_end` を同じ窓の行
  から作る。`continuations == 0` の早期 return を消した（呼び元 `start_work_unit_run` は `needs_continuation` か auto-leaf の
  ときだけ呼ぶ）。
- `credential_resume.rs` は変えていない（差分 0）。読む値が writer の無い列から導出値に変わった。
- 渡す checkpoint の選び方: 現在の窓（ADR-0072 D17 の replan の後の試行）で checkpoint を持つ最も新しい run。理由: 回収・
  credential の再開・前置きが同じ値を読めば、`needs_continuation` を選ぶ条件と前置きが読む checkpoint が食い違わない。列に
  writer を足す案は正本が 2 つになり（規約 4）、`work_unit_continuation_context` だけ全 run を探す案は credential の再開と
  D17 を覆わないので採らなかった（「## unit fix」の「### brief」4.）。
- 試験: `wu_cp_` 8 件（`wu_cp_repro_` 3・`wu_cp_keep_` 3・`wu_cp_keep_replan_` 2）、task-core の `last_checkpoint_run_` 11 件、
  `needed_before_hold_reclaimed_run` の前置きの assert。詳細は「## unit fix」の「### store」「### dispatch」。

## 直す前の失敗と直した後の通過の出力

- 直す前（unit repro、crates/ の本体を変える前）: `cargo nextest run -p task-dispatch --lib -E 'test(wu_cp_)' --no-fail-fast`
  → exit 100。6 tests run: 3 passed、3 failed。落ちたのは `wu_cp_repro_` の 3 件で、回収の 2 件は前置きの assert が
  `left: None`、`right: Some(Array [String("run 1 の成果")])`、credential の 1 件は `left: (Ready, None)`、
  `right: (NeedsContinuation, Some(Array [String("run 1 の成果")]))`。行と assert の文は「## unit repro」の「### 直す前の失敗の出力」。
- 計画 v1 の段 s-repro の統合（直す前の branch）の `bash scripts/dev/test-affected.sh` → exit 100。4123 tests run: 4120 passed、
  3 failed、11 skipped。落ちたのは同じ `wu_cp_repro_` の 3 件だけ（統合の check の log
  `integration-checks/integrate-s-repro/1796850708504-3.log`）。
- 直した後（提出時の HEAD で実行）: `cargo nextest run -p task-dispatch --lib --status-level pass -E 'test(wu_cp_) | test(needed_before_hold_reclaimed_run)'`
  → exit 0。9 tests run: 9 passed（直す前に落ちた `wu_cp_repro_` の 3 件を含む）。`bash scripts/dev/test-affected.sh` も exit 0（「## 提出時の検査」）。

## credential の再開を確かめた結果

同じ食い違いがあった。直す前の `requeue_work_unit` は writer の無い列 `work_units.last_checkpoint_run_id`（常に NULL）を読むので、
checkpoint を持つ `needs_continuation` の unit も credential の再開で `ready` に戻り、`ready` から起きた run の前置きは空になった
（`wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` が `left: (Ready, None)` で落ちた）。

同じ導出で覆った。`credential_resume.rs` は変えず、`requeue_work_unit` が `work_units_for` で読む `last_checkpoint_run_id` が
導出値になった。確かめる試験: `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint`（`needs_continuation` に戻り、
前置きに run 1 の checkpoint）、`wu_cp_keep_credential_resume_without_checkpoint_is_ready`（checkpoint の無い unit は `ready`）、
`wu_cp_keep_replan_credential_resume_ignores_the_checkpoint_before_the_replan`（replan の前の checkpoint は渡らない）、
`credential_e2e::`・`credential_resume::`。

credential の class の file の差分は、人の決定 cred-pin a（人〈rmaeda〉が選び operator が取り次いだ。2026-12-10 02:43Z）による
`crates/task-core/src/store/credential_wait_tests.rs` の `assert_eq!(crate::SCHEMA_VERSION, N);` の 1 行（127 → 128）だけ。
理由: 列を消す migration 0128 が `SCHEMA_VERSION` を 128 に上げ、この試験が版を固定しているので、直さないと
`store::credential_wait::tests::migration_creates_tables_and_version_is_81` が `left: 128`、`right: 127` で落ちる。
credential の再開の挙動の規則（`is_some()` なら `needs_continuation`）は変えていない。

## 本番への移行

人が実行する手順。この task の run は本番の DB・config・release・daemon に触れていない。config の変更は無い。

1. migration の内容: `crates/task-core/migrations/0128_drop_work_unit_last_checkpoint_run_id.sql` の SQL は
   `ALTER TABLE work_units DROP COLUMN last_checkpoint_run_id;` の 1 文。`SCHEMA_VERSION` は 127 → 128
   （`crates/task-core/src/store/migrations.rs` 8 行）。新しい release の celeris が起動するときに当たる。列は索引・trigger・
   view に使われていない（ADR 2026-12-09-wu-continuation-checkpoint D5）。
2. 昇格の前に本番の DB で確かめる（読み取り専用）。`<DB>` は `~/.config/celeris/config.toml` の `db`（または `[db] path`）の
   path（`scripts/selfdeploy/lib.sh` 63〜71 行の `sd_db_from_config` が読む値）。selfdeploy の script と同じ解決で出すには、repo の
   根（`~/workspace/agent-platform`）で `bash -c '. scripts/selfdeploy/lib.sh; echo "$SD_DB"'` を実行する（この host では
   `/local/celeris/data/db/celeris.sqlite3`、2026-12-10 に確かめた）。

   ```sh
   sqlite3 "file:<DB>?mode=ro" 'SELECT count(*) FROM work_units WHERE last_checkpoint_run_id IS NOT NULL;'
   sqlite3 "file:<DB>?mode=ro" 'SELECT COALESCE(MAX(version), 0) FROM schema_migrations;'
   ```

   期待は 1 行目が `0`、2 行目が `127`。1 行目が 0 でなければ昇格せず、件数を報告する（列に値があれば「writer が無く全行
   NULL」という ADR D5 の前提が崩れ、列を消すと値を失う）。
3. 昇格は人が GUI の「リリース」画面から行う。昇格の後に確かめる:

   ```sh
   sqlite3 "file:<DB>?mode=ro" 'PRAGMA table_info(work_units);' | grep -c last_checkpoint_run_id   # → 0（列が無い）
   sqlite3 "file:<DB>?mode=ro" 'SELECT MAX(version) FROM schema_migrations;'                        # → 128
   ```

4. 前の release a2264e8a0704（`SCHEMA_VERSION` 127）へ戻す手順。`scripts/selfdeploy/rollback.sh` を読んで確かめた結果、
   版 128 の DB では `--restore-db` が要る:
   - 49〜50 行: `PREV_SCHEMA` は `previous` の release の `manifest.json` の `schema_version`（a2264e8a0704 は 127）。
   - 53〜62 行: `DB_SCHEMA` は動いている celeris の `/api/v1/health` の `schema_version`、取れなければ `sd_db_schema_version`
     （`lib.sh` 791〜795 行。`schema_migrations` の `MAX(version)` を read-only で読む）。昇格の後は 128。
   - 66〜70 行: `[ "$PREV_SCHEMA" -ge "$DB_SCHEMA" ]` のときだけ `promote.sh` で `previous` を昇格し直す。127 ≥ 128 は偽なので
     この道に入らない。
   - 72〜74 行: `--restore-db` が無ければ `sd_die "... (SchemaTooNew). Re-run with --restore-db ..."` で止まる。旧い binary は
     版 128 の DB を `StoreError::SchemaTooNew` で開けない（`crates/task-core/src/store/mod.rs` 964 行）。
   - 78〜84 行: `--restore-db` は `backups/` の `*-pre-*.sqlite3` のうち更新時刻が最も新しい file（`*-pre-rollback.sqlite3` を
     除く）を書き戻す元にする。`promote.sh` は昇格の前に `$SD_BACKUPS/$TS-pre-<sha12>.sqlite3` を取る（`promote.sh` 194 行）。
   - 99〜101 行: 書き戻す前の DB を `$TS-pre-rollback.sqlite3` に取る。141〜144 行: daemon を止め、`cp -p "$SRC" "$SD_DB"` で
     書き戻し、`-wal`・`-shm` を消す。173 行: `Lost: everything after $SRC was taken.`

   失われる変更: 書き戻す backup を取った時点（版 128 の release の昇格の直前）から rollback までに本番の DB に書かれた全部。
   task・run・WorkUnit・events・決定・質問・chat・受信箱・usage・credential の待ちの行などが backup の時点に戻る（events も
   その後の行が消える）。消えた行は `<TS>-pre-rollback.sqlite3` に残るが、自動では戻らない。

   置き場の解決: rollback.sh は `lib.sh` を source し、`lib.sh` 25〜31 行が `~/.config/celeris/paths.env` を読む。この host の
   paths.env は `CELERIS_STATE_DIR=/local/celeris/state` と `CELERIS_BACKUPS_DIR=/local/celeris/state/backups` を置くので、
   `previous` は `/local/celeris/state/previous`（`lib.sh` 54 行の `SD_PREVIOUS`）、書き戻す元は `/local/celeris/state/backups` の
   最新の `*-pre-*.sqlite3`（`lib.sh` 49 行の `SD_BACKUPS`）になる。`~/.local/celeris/backups` は移行前の古い置き場で、
   rollback.sh は読まない。(a)(b) は同じ `lib.sh` を source して、rollback.sh と同じ path を読む。

   手順（人が実行する。repo の根 `~/workspace/agent-platform` で実行する）:

   ```sh
   # (a) previous が a2264e8a0704 を指すこと（rollback.sh 44 行の sd_previous_sha と同じ値。symlink の先の sha12 を出す）
   bash -c '. scripts/selfdeploy/lib.sh; echo "$SD_PREVIOUS -> $(sd_previous_sha)"'   # → ... -> a2264e8a0704
   # (b) 書き戻す元が版 128 の昇格の直前の backup で、版が 127 であること（rollback.sh 78〜84 行と同じ選び方）
   bash -c '. scripts/selfdeploy/lib.sh
     f=$(ls -1t "$SD_BACKUPS"/*-pre-*.sqlite3 | grep -v -- "-pre-rollback\.sqlite3$" | head -n 1); echo "$f"
     sqlite3 "file:$f?mode=ro" "SELECT MAX(version) FROM schema_migrations;"'   # → <TS>-pre-<版 128 の sha12>.sqlite3 と 127
   # (c) 戻す（SD_ACTOR・SD_REASON・SD_POLICY_REF は必須）
   SD_ACTOR=human SD_REASON='<理由>' SD_POLICY_REF='<参照>' bash scripts/selfdeploy/rollback.sh --restore-db
   # (d) 戻った後
   curl -s http://127.0.0.1:7710/api/v1/health    # schema_version が 127
   sqlite3 "file:<DB>?mode=ro" 'PRAGMA table_info(work_units);' | grep -c last_checkpoint_run_id   # → 1（列が戻る）
   ```

   (a) が a2264e8a0704 でない（版 128 の release の後に別の release を昇格した）か、(b) の file が版 128 の昇格の直前の backup で
   ない（より新しい backup がある）か、版が 127 でなければ、rollback.sh は a2264e8a0704 と版 127 の DB に戻さないので実行せず
   報告する。

   (a)(b) の path の解決は 2026-12-10 にこの host で読み取りだけで確かめた（昇格の前なので値は今の状態）: (a) は
   `/local/celeris/state/previous -> c34f6fa77ae7`（今の current が a2264e8a0704 なので previous はその前。版 128 の release を
   昇格すると a2264e8a0704 になる）。(b) は `/local/celeris/state/backups/20261209-200907-pre-a2264e8a0704.sqlite3` と `127`
   （a2264e8a0704 の昇格の直前の backup。版 128 の昇格で、より新しい `*-pre-<版 128 の sha12>.sqlite3` が増える）。

## 提出時の検査

提出時の HEAD（計画 v3 の段 s-repro の統合〈`integrate wu/fix (phase s-repro)`〉の後に、この closeout の commit
「closeout: 進捗に根本原因・直した箇所・経緯をまとめ、architecture-map の continuation と回収の行に checkpoint の導出の owner を
足す」を積んだ HEAD）で実行した。この closeout の差分は進捗と `docs/architecture-map.md` だけで、crates/ は変えていない。

- `(unset CELERIS_WU_BASE; bash scripts/dev/test-affected.sh)` → exit 0（969 秒）。基準は `git merge-base HEAD main`（task 全体の
  変更。WU の基点 `$CELERIS_WU_BASE` からは code の差分が無く、`--list` の対象が空になるため）。
  - repo health: verdict=pass（new 0・worsened 0）。1 回目は exit 1 で落ちた: `arch-map.wrong_path`（96 行に足した path
    `dispatcher/phase_integration.rs` が repo 相対でない）。`crates/task-dispatch/src/dispatcher/phase_integration.rs` に直して流し直した。
  - nextest: 9073 tests run: 9073 passed（10 slow）、35 skipped。doc test は失敗なし。
  - web: vitest 108 files・777 tests passed。`test-ts-verify`: 20 passed、0 failed。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- 直した後の通過: `cargo nextest run -p task-dispatch --lib --status-level pass -E 'test(wu_cp_) | test(needed_before_hold_reclaimed_run)'`
  → exit 0。9 tests run: 9 passed。直す前に落ちた `wu_cp_repro_` の 3 件、`wu_cp_keep_` の 3 件、`wu_cp_keep_replan_` の 2 件、
  `needed_before_hold_reclaimed_run` が通った。
- 待ちの規則と credential・lease の class の差分: `git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-ops/src/decision/
  crates/celeris-credentiald/ 'crates/task-core/src/store/credential_wait*' crates/task-dispatch/src/dispatcher/credential_gate.rs
  'crates/task-dispatch/src/credential_resume*' crates/task-api/src/handlers/secrets.rs crates/task-dispatch/src/dispatcher/leases.rs
  crates/task-dispatch/src/dispatcher/ownerless_runs.rs crates/task-dispatch/src/orphan.rs crates/task-core/src/instance.rs
  crates/celeris/src/instance.rs 'crates/task-dispatch/src/run_supervisor*' 'crates/task-dispatch/src/run_settlement*'`
  → `credential_wait_tests.rs` の 1 file・1 行だけ（`assert_eq!(crate::SCHEMA_VERSION, 127);` → `128`。人の決定 cred-pin a）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（ok）。`sh scripts/dev/check-doc-links.sh` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → この unit の変更 path は `agent-docs/progress/2026-12-09-wu-continuation-checkpoint.md` と
  `docs/architecture-map.md` の 2 つ。

## 受け入れ条件との対応

この WorkUnit（closeout）の受け入れ条件:

| 条件 | 対応 | 確かめた所 |
|---|---|---|
| 0 | 「## 根本原因」「## 直した箇所」「## 直す前の失敗と直した後の通過の出力」「## credential の再開を確かめた結果」「## 提出時の検査」 | 「## 提出時の検査」（command と exit code） |
| 1 | `docs/architecture-map.md` の continuation の行（execute continuation の session resume / checkpoint fallback）と回収の行（孤児run の回収・承認・policy）に、導出の owner（task-core の `execution_plan::checkpoint_window*`・`store::execution::checkpoint_window`）と ADR 2026-12-09-wu-continuation-checkpoint を足した。実行計画の行（23 行）は前の closeout で足してある | `grep -c wu-continuation-checkpoint docs/architecture-map.md` → 3 |
| 2 | 待ちの規則（`crates/task-ops/src/decision/`）、credential と lease の class の file の差分は `credential_wait_tests.rs` の版の固定 1 行だけ | 「## 提出時の検査」の差分の command |
| 3 | 「## 本番への移行」の 1.（migration）、2.（消す前の SQL）、4.（a2264e8a0704 へ戻す手順と `--restore-db` が要ること、失われる変更） | 「## 本番への移行」 |

task の受け入れ条件（最終 review）:

| 条件 | 対応 |
|---|---|
| 0 | `wu_cp_repro_` 3 件。直す前の失敗は「## unit repro」、直した後の通過は「## 提出時の検査」 |
| 1 | `wu_cp_keep_` 3 件・`wu_cp_keep_replan_` 2 件・`needed_before_hold_`・`orphan_work_units::`・`credential_e2e::`・`credential_resume::` が通る。credential の再開の結果は「## credential の再開を確かめた結果」 |
| 2 | 「## 提出時の検査」 |
| 3 | `crates/task-ops/src/decision/` の差分 0（`hold.rs` の `ready_holds`・`rehold_ready` を含む）。本番の DB・config・release・daemon は変えていない（「## 本番への移行」の (a)(b) の確かめは読み取りだけ）。goal-loop の task 01M9297Q5X48W0KRTP7Q02MFMS とその子孫・branch・決定・WU に触れていない |
| 4 | 「## 本番への移行」と「## credential の再開を確かめた結果」の決定 cred-pin a |

## 経緯

1. 計画 v1（planner）: 段 s-repro（repro）→ 段 s-fix（fix。子 task）→ 段 s-close（closeout）。直す前の失敗を WU の check
   `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(wu_cp_repro_)'; test $? -eq 100` で示すため、再現の試験だけの段を
   直す段の前に分けた。
2. 計画 v1 の段 s-repro の統合は落ちた（`integrate-s-repro` が `integration_failed`）。段の統合は unit の check のほかに repo の検査
   `bash scripts/dev/test-affected.sh` も流す。直す前の branch では、設計どおり落ちる `wu_cp_repro_` の 3 件でこの検査が exit 100 に
   なった（4123 tests run: 4120 passed、3 failed、11 skipped。落ちたのは `wu_cp_repro_` の 3 件だけ）。repro の exit 100 を
   期待する check 自体は統合でも通った（exit 0）。再現の試験だけの段は、段の統合の repo の検査を通れない。
3. 計画 v2（planner の replan の案）: 子 task fix を同じ段 s-repro の repro の後に移した。repro の「直す前に落ちる」check を段の統合
   から外すために `scope: true` にしたが、設計 review で差し戻された（不合格、`symptom_fix_outside_owner`）。理由: `scope` は範囲
   check（WU 自身の変更が許可範囲に収まるかを見る検査）の印で、`phase_integration.rs` の `is_repair_scope_check` が repair の範囲
   check として集める（段の統合の repair の `repair_scope_from_units` と、最終 review の repair の `review_repair_scope`）。直した後は
   `wu_cp_repro_` が通るのでこの check は exit 1 になり、repair の worker に満たせない検査が渡る。この案は採用されなかった。
4. 計画 v3（planner の replan の案。設計 review は合格、blocking 0・advisory 1）: done の repro からこの check を消し
   （`WorkUnitSpecOverridden`、変えた欄は `checks`）、直す前の失敗は進捗の「## unit repro」の出力（と repro の WU の check の log）で
   示す。fix は子 task のまま同じ段 s-repro で repro の後に置き、`integrate-s-fix` は superseded になった。この案が DB の計画の版 2
   として採用された。その後、CoS が人の決定 cred-pin a に合わせて fix と closeout の objective・受け入れ条件を書き換えた（DB の
   計画の版 3、unit・段・依存は同じ）。
5. 子 task fix（01M9ECAY8BXEEGTYTSSE4SDXV4）は自分の計画で unit adr・store・dispatch（段 s-fix）と closeout（段 s-close）を進めた。
   最終 review は戻し手順 4 の (a)(b) の path（`~/.local/celeris/...`）を不合格にし、repair で `lib.sh` を source して
   rollback.sh と同じ path を読む形に直した。
6. 計画 v3 の段 s-repro の統合（`integrate wu/fix (phase s-repro)`）は 6 つの check がすべて通った。`bash scripts/dev/test-affected.sh`
   → exit 0（9073 tests run: 9073 passed、35 skipped、repo health verdict=pass）、回帰の群の nextest・clippy・fmt・repo health も exit 0。
   この closeout はその後の HEAD で検査を流した（「## 提出時の検査」）。

## commit

task 全体（基準 `git merge-base HEAD main` から。件名だけを古い順に挙げる。統合の merge commit を含む）:

- `test: 回収・credential の再開の後の continuation の checkpoint の再現`
- `integrate wu/repro (phase s-repro)`
- `adr: checkpoint を持つ最後の run の導出と窓、列を消す根拠（ADR 2026-12-09-wu-continuation-checkpoint）と進捗の unit fix の brief`
- `store: checkpoint を持つ最後の run を runs から導く導出を SELECT と recover_work_unit に置き、列 work_units.last_checkpoint_run_id を migration 0128 で消す`
- `store: 窓と導出値の純粋な部分を execution_plan に移し、work_units の SELECT を select_work_units の 1 つの形にして SqliteStore の method と store の行を増やさない`
- `progress: unit store の 2 回目の run（純粋な部分の移動、select_work_units、repo health、提出時の検査）`
- `progress: unit store の 3 回目の run で check の衝突を確かめ、plan_issue を申告する`
- `store: credential_wait_tests.rs の版の固定 1 行を migration 0128 の版 128 に合わせる（人の決定 cred-pin a）`
- `adr: ADR-0072 に列 work_units.last_checkpoint_run_id の置き換え（ADR 2026-12-09-wu-continuation-checkpoint）の付記を足す`
- `progress: unit store の範囲の衝突を決定 cred-pin a・版の固定 1 行・ADR-0072 の付記・check の出力で書き直し、未解決の項目を解決済みにする`
- `dispatcher: continuation の前置きを導出した checkpoint の run から組み、repro の assert を導出値の確かめに替え D17 の試験を足す`
- `progress: unit dispatch の直した箇所・None → Some(run1) の理由・通過の出力・検査`
- `integrate wu/dispatch (phase s-fix)`
- `closeout: 統合後の HEAD の検査・本番への移行・受け入れ条件の対応を進捗に書き、architecture-map に checkpoint の導出の owner を足す`
- `integrate wu/closeout (phase s-close)`
- 子 task fix の branch に段 s-repro の統合（`integrate wu/repro (phase s-repro)`）を取り込んだ merge commit（件名に hash を含むので件名を挙げない）
- `progress: 戻し手順の (a)(b) を rollback.sh と同じ置き場（lib.sh が読む paths.env の previous と backups）から読む形に直す`
- `integrate wu/fix (phase s-repro)`
- `closeout: 進捗に根本原因・直した箇所・経緯をまとめ、architecture-map の continuation と回収の行に checkpoint の導出の owner を足す`
- `closeout: 進捗に提出時の HEAD の検査を書く`

## unit repro

直す前の今の code（crates/ の本体は変えていない）で、回収と credential の再開の後の continuation の run に checkpoint が
渡らないことを決定的な試験で再現した。試験は `crates/task-dispatch/src/dispatcher/tests/wu_continuation_checkpoint.rs`
（`tests/mod.rs` に登録）。一時 file の DB、`RunContext` を記録して終わらない probe の worker、store に直接組んだ run の
履歴、credential は `credential_e2e::E2e` の注入時計と mock 検証（`Scripted`）を使う。実 LLM・sleep・壁時計の待ちは
使わない（`tokio::time::timeout` は worker の起動を待つ上限だけ）。

### 守る不変条件

- どれかの run が checkpoint を残した unit が `needs_continuation` に戻ったら、次の continuation の run の前置き
  （`RunContext.continuation`）に、checkpoint を持つ前の run の checkpoint が入る。
- checkpoint を残した run の無い unit の回収は `ready` に戻り、次の run に前置きは無い。
- 最後の run が checkpoint を持つ通常の continuation（yield → `needs_continuation`）の前置きは今のまま（その checkpoint、`run_seq` = 2）。
- checkpoint の無い unit の credential の再開は `ready` に戻る。

### 既存の試験が検出できない理由

- `orphan_work_units::restart_with_checkpoint_preserves_continuation_and_counters` は回収の後の unit の状態と計数
  （`runs`・`retries`・`continuations`）だけを見て、再 dispatch した run の `RunContext.continuation` を見ない。
- `work_units::a_work_unit_yield_continues_with_a_checkpoint_scoped_to_that_work_unit` は最後の run が checkpoint を持つ
  通常の continuation だけを通る。
- `tree_decisions::needed_before_hold::needed_before_hold_reclaimed_run` は、答えの後の run の前置きが空になることを
  「範囲外」とコメントに書き、assert しない。
- credential の試験（`credential_e2e`・`credential_resume`）は checkpoint を持たない unit しか待たせない。

### 試験

| 試験 | 形 | 直す前 |
|---|---|---|
| `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint` | (1) run 1 が checkpoint を残して yield（`continuations = 1`）→ run 2（continuation）が checkpoint 無しで `cancelled` → 割り込みで lease を外し `reconcile_ownerless_runs` が回収（遷移の reason `restart_reconcile` を assert）→ `needs_continuation`（`runs = 2`、`continuations = 1`）→ 次の run の前置きに run 1 の checkpoint | 落ちる |
| `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` | (2) `restart_with_checkpoint` の形: run 1 が checkpoint を残して `cancelled`、`continuations = 0` のまま回収 → `needs_continuation` → 次の run の前置きにその checkpoint | 落ちる |
| `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` | (3) run 1 が checkpoint を残して yield した `needs_continuation` の unit を credential の gate（`credential_gate_hold`）で `blocked(waiting_for_auth)` → secret を置き mock 検証で再開 → `needs_continuation` に戻り、次の run の前置きに run 1 の checkpoint | 落ちる |
| `wu_cp_keep_reclaim_without_checkpoint_is_ready_without_prefix` | checkpoint の無い run 1 の回収 → `ready`（`restart_reconcile`）→ 次の run に前置き無し | 通る |
| `wu_cp_keep_yield_continuation_carries_the_last_checkpoint` | 最後の run が checkpoint を持つ通常の continuation → 前置きにその checkpoint、`run_seq` = 2 | 通る |
| `wu_cp_keep_credential_resume_without_checkpoint_is_ready` | checkpoint の無い unit の credential の再開 → `ready`、`blocked_reason` 無し → 次の run に前置き無し | 通る |

### 直す前の失敗の出力

`cargo nextest run -p task-dispatch --lib -E 'test(wu_cp_)' --no-fail-fast` → exit 100（6 tests run: 3 passed, 3 failed）。
build は通る。落ちた assert（行は `wu_continuation_checkpoint.rs`）:

- (1) `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint` — 274 行
  `assertion left == right failed: the continuation after the reclaim carries run 1's checkpoint`、
  `left: None`、`right: Some(Array [String("run 1 の成果")])`。その前の assert（回収の reason が `restart_reconcile`、
  回収の後が `(NeedsContinuation, 2, 1)`）は通る。
- (2) `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint` — 302 行
  `the continuation after the reclaim carries the checkpoint`、`left: None`、`right: Some(Array [String("run 1 の成果")])`。
  回収の後が `(NeedsContinuation, 1, 0)` の assert は通る。
- (3) `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` — 375 行
  `the credential resume returns to needs_continuation and the run carries run 1's checkpoint`、
  `left: (Ready, None)`、`right: (NeedsContinuation, Some(Array [String("run 1 の成果")]))`。

### 原因（fix の unit への引き継ぎ）

- (1) `Dispatcher::work_unit_continuation_context`（`crates/task-dispatch/src/dispatcher/work_units.rs`）は最後の run
  （`runs_for_work_unit` の最後）の checkpoint しか読まない（`last.checkpoint.clone()?`）。`SqliteStore::recover_work_unit`
  （`crates/task-core/src/store/execution/work_units.rs`）は「どれかの run に `checkpoint_json` がある」で
  `needs_continuation` を選ぶ。回収した run（最後の run）が checkpoint を持たないと、`needs_continuation` なのに前置きが空になる。
- (2) 同じ関数は `wu.continuations == 0` かつ最後の run が `waiting` でなければ前置きを作らない。回収は `continuations` を
  増やさないので、最初の run が checkpoint を残して止まった unit は `needs_continuation` に戻っても前置きが空になる。
- (3) は下の「credential の再開の確かめた結果」。

### credential の再開の確かめた結果

食い違いはある。(3) は `wu_cp_keep_` ではなく `wu_cp_repro_` の試験にした。

- `credential_resume::requeue_work_unit` は `work_units.last_checkpoint_run_id` の有無で `needs_continuation` / `ready` を選ぶ。
  (3) の試験は、run 1 が checkpoint を残して yield した後でも、gate で止めた直後の unit の `last_checkpoint_run_id` が `None`
  であることを assert し、この assert は通る（writer が無いという `crates/task-ops/src/replay.rs` の doc の記述どおり。
  `grep -rn last_checkpoint_run_id crates/` でも、この欄に代入するのは `WorkUnitRow::new` の `None`、replan の持ち越し
（`crates/task-ops/src/execution.rs`）と replay（`crates/task-ops/src/replay.rs`）の `None` だけで、`Some` を書く経路は無い。
読む側は `requeue_work_unit` のほかに `crates/task-ops/src/view.rs`（画面の表示）と `crates/task-api/src/types.rs`（API の欄）がある）。
- そのため checkpoint を持つ `needs_continuation` の unit は再開で `ready` に戻る。`start_work_unit_run` は
  `wu.status == NeedsContinuation`（または auto_leaf）のときだけ `work_unit_continuation_context` を呼ぶので、`ready` から
  起きた run の前置きは空になる（試験の出力 `left: (Ready, None)`）。回収の (1)(2) と同じく、`needs_continuation` を選ぶ条件と
  前置きが読む checkpoint が runs の正本から導かれていないことが原因。

### 回帰の試験

`cargo nextest run -p task-dispatch --lib -E '(test(wu_cp_keep_) | test(needed_before_hold_) | test(/orphan_work_units::/) | test(/credential_e2e::/) | test(/credential_resume::/))' --no-fail-fast`
→ exit 0（56 tests run: 56 passed）。`wu_cp_repro_` を含めた同じ群は 59 件中 56 passed、3 failed（落ちたのは `wu_cp_repro_` の 3 件だけ）、exit 100。

### 検査（提出時の HEAD で実行）

- `cargo fmt --all -- --check` → exit 0
- `cargo clippy --workspace -- -D warnings` → exit 0
- `bash scripts/dev/test-affected.sh`（対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch）→ exit 100。
  4123 tests run: 4119 passed、4 failed、11 skipped。落ちたのは `wu_cp_repro_` の 3 件（設計どおり。この unit の受け入れ条件 0）と
  `dispatcher::tests::planner_budget::review_fail_replan_planner_gets_the_planner_budget`（`left: (20, 1200)`、`right: (30, 1800)`）。
  後者はこの unit が触れていない試験で、単独で 3 回流すと 3 回とも通る
  （`cargo nextest run -p task-dispatch --lib -E 'test(=dispatcher::tests::planner_budget::review_fail_replan_planner_gets_the_planner_budget)'` → exit 0 ×3）。
  全体の実行の負荷の下でだけ落ちる既知の flake（未修正）。
- crates/ の本体の差分: `git diff --stat $CELERIS_WU_BASE -- crates/` は `crates/task-dispatch/src/dispatcher/tests/` の 2 file
  （`mod.rs` の登録 3 行と新しい `wu_continuation_checkpoint.rs`）だけ。

### 変更

- `test: 回収・credential の再開の後の continuation の checkpoint の再現` — 上の 6 件の試験を足した（試験だけ）。

## unit fix

設計は [ADR 2026-12-09-wu-continuation-checkpoint](../adr/2026-12-09-wu-continuation-checkpoint.md)。unit adr は ADR とこの節の
brief・adr を書いた（code は変えていない）。実装は unit store（task-core）と unit dispatch（task-dispatch）が続ける。

### brief

1. **根本原因**: checkpoint の正本は `runs.checkpoint_json` なのに、3 つの読み手が別の材料で checkpoint の有無を決めている。
   `recover_work_unit` は unit のどれかの run（replan の前も含む）、`work_unit_continuation_context` は最後の run だけ
   （かつ `continuations > 0` か wait の後だけ）、`credential_resume::requeue_work_unit` は writer の無い列
   `work_units.last_checkpoint_run_id`（常に NULL）を読む。症状は continuation の run の前置き（`RunContext.continuation`）が
   空になること（「## unit repro」の 3 件）。
2. **責務 owner**: 導出は task-core の store（`crates/task-core/src/store/execution/`。`runs` と `work_units` の行を持つ）。
   前置きの組み立ては task-dispatch の `Dispatcher::work_unit_continuation_context`。`credential_resume.rs` は導出値を読むだけで
   変えない。
3. **既存の再利用先**: `runs_for_work_unit`（窓の行の読み取り。並びを ADR D2 に揃える）、`WorkUnitRow.last_checkpoint_run_id`
   （欄と API の欄・画面の表示をそのまま使い、値を導出値にする）、試験の道具は `dispatcher/tests/wu_continuation_checkpoint.rs`・
   `orphan_work_units.rs`・`credential_e2e::E2e`。
4. **選択肢**: A（`runs.checkpoint_json` を正本に「現在の窓の checkpoint を持つ最後の run」を store の導出 1 つで出し、SELECT が
   `WorkUnitRow.last_checkpoint_run_id` に入れる）を採る。B（列に writer を足す）は run の終わり・回収・replan・replay の全部に
   書き込みを足し、`runs.checkpoint_json` と列の 2 つが正本になるので採らない（規約 4）。C（`work_unit_continuation_context`
   だけ全 run を探す）は credential の再開（列を読む）と D17（replan の前の run を数えない）を覆わず、`recover_work_unit` との
   食い違いも残るので採らない。窓の案の比較は下の「### adr」。
5. **新しい状態・分岐・fallback・port**: 新しい状態は無い（列を消して導出に替える）。分岐は 2 つ: 窓の上限を
   `last_run_id` の行が無いときに 1 減らす（隙間の扱い）、`work_unit_continuation_context` が `needs_continuation` の unit に
   `continuations = 0` でも前置きを渡す。fallback・port は無し。
6. **撤去対象**: 列 `work_units.last_checkpoint_run_id`（新しい migration で DROP COLUMN）、INSERT・UPDATE の bind、
   replan（`crates/task-ops/src/execution.rs`）と replay（`crates/task-ops/src/replay.rs`）の `= None`、`replay.rs` の「未配線」の
   doc、`recover_work_unit` の独自の `EXISTS`、`work_unit_continuation_context` の最後の run だけを読む `last.checkpoint.clone()?`、
   `needed_before_hold_reclaimed_run` の「前置きは空（範囲外）」の注記、repro の試験の `None` の assert（`Some(run1)` に替える）。
7. **不変条件と試験**: checkpoint を持つ窓の run がある unit が `needs_continuation` に戻ったら、次の run の前置きにその
   checkpoint が入る（`wu_cp_repro_` 3 件）。replan の前の run の checkpoint は新しい版の unit に渡らず、回収・credential の
   再開は `ready` に戻る（`wu_cp_keep_replan_`）。checkpoint の無い unit の回収・credential の再開は `ready`、最後の run が
   checkpoint を持つ通常の continuation は今の前置き（`wu_cp_keep_` 3 件）。窓の規則（隙間・同値・空の窓）は task-core の
   `last_checkpoint_run_` の試験。待ちの規則・lease・credential の class は変えない（`needed_before_hold_`・`orphan_work_units::`・
   `credential_e2e::`・`credential_resume::` などが通る）。

### adr

窓の決め方（ADR D2）の要点:

- ADR-0072 D17 の replan は `work_units.runs` を 0 に戻し、`last_run_id` を落とす。run の行は残る。run の開始は
  (1) `runs + 1` と `last_run_id`（`acquire_work_unit_lease` か `work_unit_transition`）、(2) `run_index_start`
  （`seq = ` (1) の後の `runs`）の 2 つの書き込みで、間で落ちると「`runs` は増えたが行が無い」隙間ができる。
- `work_unit_id` を持つ行を書く経路は `start_work_unit_run` の `run_index_start` と replay の `runs_replace` の 2 つだけで、
  どちらも窓の i 番目の試行に `seq = i` を付ける（replan で 1 から数え直す）。
- 件数の窓（最後の `runs` 件）は隙間で replan の前の行を含む。時刻の窓（計画の採用より後に始まった run）は別の書き込みの
  壁時計を比べ、RFC 3339 の文字列を比べられず、固定の `started_at` を持つ既存の試験の前提を崩す。どちらも採らない。
- 採用: 行を `started_at`（同じなら `seq`）の順に並べ、上限 `k = runs`（`last_run_id` の行が無ければ `runs − 1`）から、新しい
  方へ遡って `seq` が k 以下で 1 つ新しい行の `seq` より小さい間を窓にする。導出値は窓の中で checkpoint を持つ最も新しい run。
- 最新の試行の行が無い隙間（落ちた直後の回収）は `last_run_id` で正しく扱う。残る隙間（replan の後の最初の試行の行が無く、
  replan の前の最も新しい行の `seq` が窓の最初の行の `seq` より小さく、その古い行が checkpoint を持つ）は受け入れ、
  「## 未解決」に書く。
- `work_unit_continuation_context` は、導出値があり、`continuations > 0`・窓の最も新しい行が `waiting`・unit が
  `needs_continuation` のどれかのときに前置きを渡す（auto-leaf と wait の後は今と同じ）。checkpoint は導出値の run、
  `previous_end` は窓の最も新しい行、`prior_runs` は窓の行、`run_seq` は `runs + 1`。
- 列 `work_units.last_checkpoint_run_id` は writer が無く全行 NULL（grep の結果は ADR D5）。人が本番で消す前に
  `SELECT count(*) FROM work_units WHERE last_checkpoint_run_id IS NOT NULL;` が 0 であることを確かめる。API の欄は残り、
  値は導出値になる。

### store

unit store（task-core・task-ops）。導出を store に 1 つ置き、SELECT と `recover_work_unit` をそれに揃え、列を消した。
task-dispatch は変えていない（unit dispatch が続ける）。

直した箇所:

- `crates/task-core/src/execution_plan/scheduling.rs`: ADR D2 の窓と D1 の導出値を決める純粋な関数（`pub`、
  `task_core::execution_plan` から出る）。`CheckpointWindowRun`（`run_id`・`seq`・`has_checkpoint`）、
  `checkpoint_window_start`（上限 `k = runs`、`last_run_id` の行が無ければ `runs - 1`。新しい行から `seq` が k 以下で
  1 つ新しい行の `seq` より小さい間）、`last_checkpoint_run_id`（窓の中で checkpoint を持つ最も新しい行）、窓の行の一覧
  `checkpoint_window(&WorkUnitRow, Vec<RunRow>) -> Vec<RunRow>`（同じ `checkpoint_window_start` を使う。unit dispatch は
  `checkpoint_window(&wu, store.runs_for_work_unit(&wu.id)?)` で前置きの `prior_runs`・`previous_end` を作る）。
- `crates/task-core/src/store/execution/checkpoint_window.rs`（新規）: work_units を読む SELECT の唯一の形
  `select_work_units(conn, filter, args)`（列の一覧はここだけ）と 1 行版 `select_work_unit(conn, id, task_id)`、導出の読む部分
  `with_last_checkpoint_run_id(conn, wu)`（同じ接続で `runs` の `run_id, seq, checkpoint_json IS NOT NULL` を
  `started_at, seq` の順に読み、`last_checkpoint_run_id` で `WorkUnitRow.last_checkpoint_run_id` を入れる）。どれも
  `pub(in crate::store)` の自由関数で、`SqliteStore` の method は増やしていない。`runs` は外の SELECT が行を返している間
  （外の文が終わるまで続く暗黙の読み取り transaction、または呼び出し側の transaction）に読むので、unit の行と同じ snapshot。
- `store/execution/work_units.rs`: `work_units_for`・`work_unit_get`・`acquire_work_unit_lease` の読み直しが
  `select_work_units`／`select_work_unit` を通す。`recover_work_unit` は独自の `EXISTS (... checkpoint_json IS NOT NULL)` を
  消し、同じ transaction で `with_last_checkpoint_run_id(expected)` の値で `needs_continuation` / `ready` を選ぶ。
  `insert_work_unit_tx`・`update_work_unit_tx` から列と bind を消し、`row_to_work_unit` の列の番号を詰めた（欄は `None` で
  組み、`select_work_units` が導出値を入れる）。
- `store/execution/tree.rs`: `tree_child_create` と木の取り込みの 2 つの SELECT も `select_work_unit` を通す。
- `store/execution/runs.rs`: `runs_for_work_unit` の並びを `started_at ASC, seq ASC`（ADR D2 の並び）にした。
- `crates/task-core/migrations/0128_drop_work_unit_last_checkpoint_run_id.sql`（`ALTER TABLE work_units DROP COLUMN
  last_checkpoint_run_id`）、`migration_registry.rs` に登録、`store/migrations.rs` の `SCHEMA_VERSION` を 128 にした。
- `crates/task-core/src/execution_plan/scheduling.rs`: `WorkUnitRow.last_checkpoint_run_id` の doc を「列を持たない読み取り
  専用の導出値」にした。
- repo health（`bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"`）: 1 回目の run の形（純粋な部分も store に置き、
  `SqliteStore` の method 3 つ）は `size.responsibility-growth` の 2 件（`SqliteStore` の method 514 → 517、store の module の
  本体の行 16893 → 16975）で落ちた。2 回目の run で純粋な部分を `execution_plan` に移し、読む部分を自由関数にし、5 つの
  SELECT の列の一覧を `select_work_units` の 1 か所に寄せた。method は 514 のまま、store の行は base を超えない。
- `crates/task-ops/src/execution.rs`（replan の持ち越し）と `replay.rs`（再構築の replan）の `= None` を消した。`replay.rs` の
  `rebuild_work_units_and_runs` の doc の「未配線」を、欄が導出値で replay は書かない（`wu_field_pairs` は比べない）ことに
  書き直した（`runs.session_id` の「未配線」は残る）。
- 版 127 を固定していた試験を 128 にし、新しい DB を巻き戻して古い DB を模す試験に、0126 の前例と同じく
  `ALTER TABLE work_units ADD COLUMN last_checkpoint_run_id TEXT` を足した（`store/tests.rs`・`routing_log_tests.rs`・
  `routing_evidence.rs`・`route_records.rs`・`roadmap_tests.rs`・`script_domains_tests.rs`、範囲の外の `delivery.rs`・
  `cron/store_tests.rs`・`cluster_job/tests.rs`、`crates/campaign/src/ops_r1_trace.rs` の対応版数に 128）。
- 試験の fixture `store/tests.rs` の `adopt_sample_plan_with_running_task` を `pub(crate)` にした。

試験（`crates/task-core/src/store/execution/checkpoint_window_tests.rs`。名前は `last_checkpoint_run_`）:

| 試験 | 確かめること |
|---|---|
| `last_checkpoint_run_picks_the_newest_checkpoint_in_the_window` | 窓の中で checkpoint を持つ最も新しい run を選ぶ |
| `last_checkpoint_run_is_none_without_a_checkpoint_in_the_window` | checkpoint が無ければ `None` |
| `last_checkpoint_run_excludes_runs_before_the_replan` | replan の直後（`runs = 0`）の窓は空、replan の前の行は窓の外 |
| `last_checkpoint_run_treats_a_missing_latest_attempt_as_a_gap` | `last_run_id` の行が無い隙間（上限 `runs - 1`） |
| `last_checkpoint_run_skips_a_missing_older_attempt` | 窓の中の古い試行の行が無い隙間 |
| `last_checkpoint_run_accepts_the_documented_residual_gap` | ADR D2 の「残る隙間」の挙動を固定する |
| `last_checkpoint_run_select_fills_the_derived_value` | `work_unit_get`・`work_units_for` が導出値を、`checkpoint_window` が同じ窓を出す |
| `last_checkpoint_run_orders_equal_started_at_by_seq` | 同じ `started_at` の行を `seq` の順に並べる（rowid の順に頼らない） |
| `last_checkpoint_run_recover_work_unit_uses_the_derivation` | 回収: checkpoint 無し → `ready`、窓に checkpoint → `needs_continuation`（最後の run が持たなくても、行を書く前に落ちても） |
| `last_checkpoint_run_recover_after_replan_ignores_earlier_checkpoints` | replan の前の run だけが checkpoint を持つ unit の回収は `ready`（旧い `EXISTS` は `needs_continuation` を選んだ） |
| `last_checkpoint_run_column_is_dropped_by_migration_128` | schema 127 の DB に 0128 を当てると列が消え、行は残る |

試験を足す理由: 既存の試験は列 `last_checkpoint_run_id` が常に NULL であること（writer が無い）を前提にしていて、導出値を
読む試験が無い。`recover_work_unit` の試験（`orphan_work_units::`）は「どれかの run に checkpoint」の判定を通るだけで、
replan の前の run・行を書く前に落ちた run・同じ `started_at` を区別しない。窓の規則と列の削除はここでしか確かめられない。

試験の出力（4 回目の run の提出時の HEAD で実行）:

- `cargo nextest run -p task-core -p task-ops -p celeris-campaign --no-fail-fast` → exit 0。3207 tests run: 3207 passed
  （11 slow）、10 skipped。`-E 'test(last_checkpoint_run_) | test(credential_wait::tests::migration_creates_tables_and_version_is_81) | test(ops_r1_trace)'`
  に絞ると 15 tests run: 15 passed（`last_checkpoint_run_` の 11 件、版の固定の試験、`ops_r1_trace` の試験）。
- `cargo check --workspace --tests` → exit 0（警告は vendor の deno_core と `goal_loop_impl_e2e.rs` の既存の 2 件だけ）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- task の受け入れ条件 6 の command（credential・lease の class と `task_ops::decision` の差分、`credential_wait_tests.rs` の
  版の固定 1 行の例外）→ exit 0（差分の一覧も、版の固定以外の行も空）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path に `crates/task-dispatch` は無い（`git merge-base HEAD main` からの
  `crates/task-dispatch` の差分は unit repro の試験 2 file だけ）。

2 回目の run の出力（参考。`credential_wait_tests.rs` を直す前）:

- `cargo nextest run -p task-core -p task-ops --no-fail-fast` → exit 100。2226 tests run: 2225 passed、1 failed、1 skipped。
  落ちたのは `store::credential_wait::tests::migration_creates_tables_and_version_is_81`（`left: 128`、`right: 127`）だけ。
- `cargo nextest run -p task-dispatch -p celeris -p celerisctl -p task-api -p celeris-campaign --no-fail-fast -E 'test(wu_cp_) | test(project_evidence_integrity) | test(orphan_work_units::) | test(credential_e2e::) | test(credential_resume::) | test(needed_before_hold_) | test(cluster_job_wait::) | test(continuation_cap::) | test(session_resume::) | test(work_units::) | test(ops_r1_trace) | test(instance_handoff) | test(unpromoted) | test(no_migrate) | test(replay)'`
  → exit 100。205 tests run: 202 passed、3 failed。落ちたのは `wu_cp_repro_` の 3 件だけ（unit dispatch が直す）。
  `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` は 369 行の `last_checkpoint_run_id == None` の assert で
  `left: Some("<run 1 の id>")` になった（導出値が run 1 を指す。unit dispatch が `Some(run1)` に替える）。回収の 2 件は前置き
  （`work_unit_continuation_context`）が今のままなので、直す前と同じ assert で落ちる。
- `cargo check --workspace --tests` → exit 0（警告は vendor の deno_core と `goal_loop_impl_e2e.rs` の既存の 2 件だけ）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0（verdict=pass、new 0・worsened 0）。
- WU の check の grep（`last_checkpoint_run_id *= *(\?|None)` が無い・`EXISTS (SELECT 1 FROM runs WHERE work_unit_id` が無い・
  `DROP COLUMN last_checkpoint_run_id` の migration がある）→ exit 0。credential・lease の class と `task_ops::decision` の
  `git diff --quiet $(git merge-base HEAD main) -- …` → exit 0。

範囲の衝突（解決済み）:

- 列を消す migration 0128 は `SCHEMA_VERSION` を 128 に上げる。版を固定する試験が credential の class の
  `crates/task-core/src/store/credential_wait_tests.rs:56` にあり、2・3 回目の run の計画では、この 1 行を直すと WU の check
  （credential の class の差分 0）と task の受け入れ条件 3 に反した。3 回目の run は `yield.plan_issue` で計画の直しを申告した
  （そのときの nextest の check は exit 100、2226 tests run: 2225 passed、1 failed。範囲 check は下の 4 file で exit 1）。
- 人の決定 cred-pin の答えは a（人〈rmaeda〉が選び、operator が取り次いだ。2026-12-10 02:43Z）。列を消し、
  `credential_wait_tests.rs` の `assert_eq!(crate::SCHEMA_VERSION, N);` の 1 行だけを例外とする。credential・lease の class と
  `task_ops::decision` の挙動は変えない。task の受け入れ条件（6・7）と目的の「変えないもの」は CoS がこの例外を含む文に書き換えた。
- 4 回目の run の差分（commit「store: credential_wait_tests.rs の版の固定 1 行を migration 0128 の版 128 に合わせる（人の決定 cred-pin a）」）:

  ```diff
  @@ -56 +56 @@ fn migration_creates_tables_and_version_is_81() {
  -    assert_eq!(crate::SCHEMA_VERSION, 127);
  +    assert_eq!(crate::SCHEMA_VERSION, 128);
  ```

  この file のほかの行は変えていない。`grep -rnE 'SCHEMA_VERSION, *1[0-9]{2}|schema_version\(\)[^;]*1[0-9]{2}\)' crates --include=*.rs`
  に 128 以外の版の固定は残っていない。
- 版の固定と巻き戻しの fixture を直した範囲外の 4 file（`crates/task-core/src/delivery.rs`・`crates/task-core/src/cron/store_tests.rs`・
  `crates/task-core/src/cluster_job/tests.rs`・`crates/campaign/src/ops_r1_trace.rs` の対応版数）は計画 v2 の範囲に入った。
- 旧い記述の撤去の記録（commit「adr: ADR-0072 に列 work_units.last_checkpoint_run_id の置き換え（ADR 2026-12-09-wu-continuation-checkpoint）の付記を足す」）:
  `agent-docs/adr/0072-task-execution-decomposition.md` の末尾に節「ADR 2026-12-09-wu-continuation-checkpoint による置き換え
  （2026-12-09）」を足した。D5 の表 `work_units` の列 `last_checkpoint_run_id`（173 行）、「Phase E2b 実装時の逸脱・明確化」の
  「`runs.session_id` と `work_units.last_checkpoint_run_id` は常に `None` にした」（1233〜1236 行）、「Phase E4b 実装時の逸脱・明確化」の
  「『常に `None`』で妥協している」（1421 行）の `last_checkpoint_run_id` の部分が、migration 0128 と `runs.checkpoint_json` からの導出
  で置き換わったことを書いた。既存の 1695 行は変えていない（足す前の file と先頭 1695 行の `diff` が差分 0）。

### dispatch

unit dispatch（task-dispatch）。前置きを store の導出値から組み、repro の試験の固定を導出値の確かめに替え、D17 の試験を
足した。credential・lease の class の file と `task_ops::decision` は変えていない。

直した箇所:

- `crates/task-dispatch/src/dispatcher/work_units.rs` の `Dispatcher::work_unit_continuation_context`:
  - 最後の run だけを読む `last.checkpoint.clone()?` を消し、`wu.last_checkpoint_run_id`（store の `select_work_units` が
    `runs` から導いた、現在の窓の checkpoint を持つ最後の run）の run の checkpoint を読む。導出値が無ければ前置きを作らない。
  - 窓の行は `task_core::execution_plan::checkpoint_window(wu, runs_for_work_unit(..))`（store と同じ `checkpoint_window_start`）
    で得る。`previous_end`・`cluster_jobs`（`waiting` の判定）は窓の最も新しい行、`prior_runs` は窓の行だけから作る
    （replan の前の行は出さない）。`run_seq` は今と同じ `wu.runs + 1`。導出値の run が窓に無ければ（SELECT と窓の読み取りの
    間に行が変わった）前置きを作らない。
  - 関数の中の `if wu.continuations == 0 && !after_wait { return None; }` を消した。唯一の呼び出し元 `start_work_unit_run` は
    `wu.status == NeedsContinuation`、または auto-leaf で `continuations > 0` のときだけ呼ぶ（この条件は変えていない）。
    ADR D4 の条件（導出値があり、`continuations > 0`・窓の最も新しい行が `waiting`・`needs_continuation` のどれか）の後半は
    呼び出し元の条件でいつも満たされるので、関数の中に同じ条件を 2 度書かない。`needs_continuation` の unit には
    `continuations = 0` でも前置きが渡る（回収・credential の再開）。wait の後と auto-leaf の扱いは今と同じ。
  - `start_work_unit_run` が呼ぶ時点の `wu` の status を確かめた: `wu` は `wu_dispatch_gate`（v2 は `wu_dispatch_gate_v2`）が
    `work_units_for` で読んだ行で、`dispatch_run.rs` の `acquire_work_unit_lease`（v2 は unit を `running` にし `runs` を足す）
    より前の値を持つ。status は `needs_continuation`（または `ready`）、`runs`・`last_run_id` は前の試行のまま、
    `last_checkpoint_run_id` は同じ読み取りの導出値。`work_unit_continuation_context` は次の run の `run_index_start` より前に
    呼ばれるので、窓は前の試行までの行で決まる。
- `crates/task-dispatch/src/dispatcher/tests/wu_continuation_checkpoint.rs`:
  - (a) `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint` の `last_checkpoint_run_id == None` の assert を
    `Some(run1)` に替えた。理由: 直す前のこの assert は、列 `work_units.last_checkpoint_run_id` に writer が無いという不具合
    （credential の再開が `ready` を選ぶ原因）を固定していた。列を消して欄を `runs` からの導出値にしたので、同じ場所で
    「止めた時点の導出値が run 1 を指す」ことを確かめる。試験の最後の assert（再開で `needs_continuation` に戻り、前置きに
    run 1 の checkpoint）は、`requeue_work_unit` がこの値の `is_some()` で選ぶので、この値に依る。弱めたのではなく、
    不具合の固定を直した後の値の確かめに替えた。ほかの assert は変えていない。試験の doc もそれに合わせた。
  - (b) `wu_cp_keep_replan_reclaim_ignores_the_checkpoint_before_the_replan` と
    `wu_cp_keep_replan_credential_resume_ignores_the_checkpoint_before_the_replan` を足した（ADR-0072 D17）。replan は
    task_ops の本物の経路 `task_ops::execution::replan`（`PlanOrigin::Fixture`、unit `a` の objective を変えた版）を使い、
    store での再現は使っていない。replan の前の run（`started_at` を replan の後の run より前にした）が checkpoint を残して
    yield した `needs_continuation` の unit を持ち越すと、replan の後は `ready`・`runs = 0`・`continuations = 0`・
    `last_run_id = None`・導出値 `None` になる（道具 `Fixture::replan` が assert する）。回収の試験は replan の後の run
    （checkpoint 無し）を割り込みで止めて `restart_reconcile` で回収し、`(Ready, runs 1, continuations 0, 導出値 None)`、次の run
    に前置き無し。credential の試験は gate で止めて再開し、導出値 `None`・`(Ready, blocked_reason None)`、次の run に前置き無し。
    守る不変条件: replan の前の run の checkpoint は新しい版の unit の回収・credential の再開・前置きに渡らない。既存の試験は
    replan をまたぐ unit を回収・再開しないので検出できない。
  - 道具: `add_run_at`（`started_at` を指定する `add_run`。`add_run` はこれを固定の時刻で呼ぶ）と `Fixture::replan`。
    module の doc の不変条件と「検出できない理由」を D17 の窓と直した後の注記に合わせた。
- `crates/task-dispatch/src/dispatcher/tests/tree_decisions/needed_before_hold.rs` の `needed_before_hold_reclaimed_run`: 注記
  「前置きは空（既存の `work_unit_continuation_context` の挙動で、この試験の範囲外）」を、前置きは窓の中で checkpoint を持つ
  最後の run（y の最初の run）から組む、に直し、`runs[1].continuation` の checkpoint の `completed` が `["step 0"]` である
  assert を足した。足した理由: この試験の回収は `abort_stale_runs` → `close_aborted_run` → `recover_work_unit`（遷移の reason
  `aborted`）で、`wu_cp_repro_` の回収（`restart_reconcile`）とは別の経路である。注記だけ直すと、この経路で前置きが入ることを
  確かめる試験が無い。ほかの assert は変えていない。
- 行数: 1 回目の形（関数の中の判定を `needs_continuation` を足した 6 行の `if` で残し、doc を 5 行足した）は
  `bash scripts/dev/test-affected.sh` の repo health で落ちた（`source-size`: `work_units.rs` の production_size 2064 が
  比較の版 a2264e8a0704 の 2048 を超えた。`size.responsibility-growth` も同じ file）。上の判定の削除と doc を 3 行に収めて
  2047 行（`scripts/dev/source-size-report.py` の `analyze_rust_file`）にし、2 回目は health が pass した。

通過の出力（提出時の HEAD で実行）:

- `cargo nextest run -p task-dispatch --lib --status-level pass -E 'test(wu_cp_) | test(needed_before_hold_reclaimed_run)'`
  → exit 0。9 tests run: 9 passed。直す前に落ちた `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint`・
  `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint`・`wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint`
  の 3 件、`wu_cp_keep_` の既存 3 件、`wu_cp_keep_replan_` の 2 件、`needed_before_hold_reclaimed_run` が通った。
  （直す前の 3 件の失敗は「## unit repro」の「直す前の失敗の出力」。unit store の後、この unit の前は回収の 2 件が同じ
  前置きの assert で落ちていた〈「### store」の 2 回目の run の出力〉。）
- task の受け入れ条件 2 の command:
  `cargo nextest run -p task-core -p task-ops -p task-dispatch --no-tests=fail -E 'test(wu_cp_keep_replan_)'` → exit 0
  （2 tests run: 2 passed）。
  `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(wu_cp_) | test(needed_before_hold_) | test(orphan_work_units::) | test(credential_e2e::) | test(credential_resume::) | test(cluster_job_wait::) | test(continuation_cap::) | test(session_resume::) | test(replay)'`
  → exit 0（139 tests run: 139 passed）。

検査（提出時の HEAD で実行）:

- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` → exit 0。
- `bash scripts/dev/test-affected.sh`（WU の基点 `$CELERIS_WU_BASE` から。対象 crate: celeris・celeris-campaign・celerisctl・
  llm-proxy・task-dispatch）→ exit 100。repo health は verdict=pass（new 0・worsened 0）。4125 tests run: 4124 passed、
  1 failed、11 skipped。落ちたのは `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait` で、
  360 秒の後に「stage `control_2_run_to_completion` stalled (child did not exit; insurance 240s)」（子 process が保険の時間内に
  終わらない）。全体の実行の最後で soak の試験と並んで走り、load average は 15〜18 だった。単独では
  `cargo nextest run -p celeris-campaign --test dagbench_process -E 'test(recovery_notice_continuation_celeris_after_wait)'`
  → exit 0（6.8 秒）を 2 回、同じ binary の全件 `cargo nextest run -p celeris-campaign --test dagbench_process` → exit 0
  （15 tests run: 15 passed、34.6 秒）。負荷の下でだけ止まる flake と判断した（未修正。closeout の統合後の HEAD で
  もう一度流す）。
- task の受け入れ条件 6 の command（credential・lease の class と `task_ops::decision` の差分、`credential_wait_tests.rs` の版の
  固定 1 行の例外）→ exit 0（差分の一覧も、版の固定以外の行も空。`credential_wait_tests.rs` の差分は
  `assert_eq!(crate::SCHEMA_VERSION, 127);` → `128` の 1 行だけ）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → この unit の code の変更 path は `crates/task-dispatch/src/dispatcher/work_units.rs`・
  `tests/wu_continuation_checkpoint.rs`・`tests/tree_decisions/needed_before_hold.rs` の 3 つ（と、この進捗 file）。

commit:

- `dispatcher: continuation の前置きを導出した checkpoint の run から組み、repro の assert を導出値の確かめに替え D17 の試験を足す`
- `progress: unit dispatch の直した箇所・None → Some(run1) の理由・通過の出力・検査`

### 子 task の closeout（段 s-fix の統合の後）

子 task fix の unit closeout。子 task の段 s-fix の統合（`integrate wu/dispatch (phase s-fix)`）の後の HEAD で検査を流し、
この節と architecture-map の実行計画の行を仕上げた。crates/ と ADR-0072 は変えていない。この節にあった「本番への移行」は
「## 本番への移行」に、commit の一覧は「## commit」に移した。

#### 直した後の通過の出力（段 s-fix の統合の後の HEAD）

提出時の HEAD（段 s-fix の統合の後）で実行した。直す前の失敗の出力は「## unit repro」の「直す前の失敗の出力」。

- `cargo nextest run -p task-dispatch --lib --status-level pass -E 'test(wu_cp_) | test(needed_before_hold_reclaimed_run)'`
  → exit 0。9 tests run: 9 passed。直す前に落ちた `wu_cp_repro_reclaimed_continuation_gets_the_earlier_checkpoint`・
  `wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint`・`wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint`
  の 3 件、`wu_cp_keep_` の 3 件、`wu_cp_keep_replan_` の 2 件、`needed_before_hold_reclaimed_run` が通った。
- task の受け入れ条件 2 の command:
  - `cargo nextest run -p task-core -p task-ops -p task-dispatch --no-tests=fail -E 'test(wu_cp_keep_replan_)'` → exit 0
    （2 tests run: 2 passed。`wu_cp_keep_replan_reclaim_ignores_the_checkpoint_before_the_replan`・
    `wu_cp_keep_replan_credential_resume_ignores_the_checkpoint_before_the_replan`）。
  - `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(wu_cp_) | test(needed_before_hold_) | test(orphan_work_units::) | test(credential_e2e::) | test(credential_resume::) | test(cluster_job_wait::) | test(continuation_cap::) | test(session_resume::) | test(replay)'`
    → exit 0（139 tests run: 139 passed）。

#### credential の再開と決定 cred-pin

- 決定 cred-pin の答えは a（人〈rmaeda〉が選び、operator が取り次いだ。2026-12-10 02:43Z）。列
  `work_units.last_checkpoint_run_id` を消す migration 0128 で `SCHEMA_VERSION` が 128 に上がるので、credential の class の
  `crates/task-core/src/store/credential_wait_tests.rs` の `assert_eq!(crate::SCHEMA_VERSION, N);` の 1 行（56 行、127 → 128）だけを
  例外として直した。この file のほかの行と、credential・lease の class のほかの file、`task_ops::decision` は変えていない
  （task の受け入れ条件 6 の command → exit 0）。
- `crates/task-dispatch/src/credential_resume.rs` は変えていない（差分 0）。`requeue_work_unit` の規則は今までと同じで、
  `store.work_units_for(task_id)` で読んだ unit の `last_checkpoint_run_id.is_some()` なら `needs_continuation`、無ければ
  `ready` を選ぶ（320〜328 行）。変わったのは読む値だけで、writer の無い列（常に NULL）から、`select_work_units` が
  `runs.checkpoint_json` から導いた「現在の窓の checkpoint を持つ最後の run」になった。このため checkpoint を持つ unit は
  credential の再開で `needs_continuation` に戻り、次の run の前置きにその checkpoint が入る。root の依頼の 3「同じ食い違いが
  あれば同じ直しで覆う」は、この同じ導出で覆った。確かめる試験: `wu_cp_repro_credential_resume_keeps_the_continuation_checkpoint`
  （`needs_continuation` と run 1 の checkpoint）、`wu_cp_keep_credential_resume_without_checkpoint_is_ready`（checkpoint の無い
  unit は `ready`）、`wu_cp_keep_replan_credential_resume_ignores_the_checkpoint_before_the_replan`（replan の前の checkpoint は
  渡らない）、`credential_e2e::`・`credential_resume::`（上の 139 件に入る）。

#### 子 task の closeout の検査（段 s-fix の統合の後の HEAD）

提出時の HEAD（段 s-fix の統合の後。この unit の commit は進捗と `docs/architecture-map.md` だけで、crates/ は変えていない）で実行した。

- `(unset CELERIS_WU_BASE; bash scripts/dev/test-affected.sh)` → exit 0（1090 秒）。基準は `git merge-base HEAD main`
  （task 全体の変更。この WU の基点 `$CELERIS_WU_BASE` からは code の差分が無く対象が空になるので、task の受け入れ条件 8 と
  同じ基準で 1 回流した）。対象 crate は celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・
  celerisctl・e2e・llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker の 14。
  - repo health: verdict=pass（new 0・worsened 0）。
  - nextest: 9073 tests run: 9073 passed（13 slow）、35 skipped。doc test は全部 ok。
  - web: `tsc -b` は exit 0、vitest は 108 files・777 tests passed、`node --test server/*.test.mjs` は 110 pass・0 fail。
  - `test-ts-verify.sh`: 20 passed、0 failed。
  - 既知の flake（`planner_budget::review_fail_replan_planner_gets_the_planner_budget`、`dagbench_process
    recovery_notice_continuation_celeris_after_wait`）はこの実行では落ちなかったので、単独の再実行はしていない。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- task の受け入れ条件 6 の command → exit 0（credential・lease の class と `task_ops::decision` の差分は空、
  `credential_wait_tests.rs` の差分は版の固定 1 行だけ）。
- 旧い仕組みの残り: `grep -rn 'last_checkpoint_run_id *=' crates --include=*.rs`（試験を除く）は
  `store/execution/checkpoint_window.rs` 62 行の導出の代入だけ。`EXISTS (SELECT 1 FROM runs WHERE work_unit_id` は 0 件。
  `work_unit_continuation_context` の `last.checkpoint.clone()` は 0 件。
- `sh scripts/dev/check-doc-links.sh` → exit 0（ok）。`sh scripts/dev/check-adr-numbers.sh` → exit 0（ok、492 files）。
  `sh scripts/dev/progress-index.sh --check` → exit 0（ok）。task の受け入れ条件 4 の grep（migration の `DROP COLUMN`、
  進捗の「本番への移行」・`rollback.sh`・`--restore-db`・`a2264e8a0704`）→ exit 0。

#### 子 task の受け入れ条件との対応

| 条件 | 対応 | 確かめた所 |
|---|---|---|
| 0・1 | ADR `agent-docs/adr/2026-12-09-wu-continuation-checkpoint.md` | `sh scripts/dev/check-adr-numbers.sh` → exit 0（「#### 子 task の closeout の検査」） |
| 2・3 | `wu_cp_repro_` 3 件・`wu_cp_keep_replan_` 2 件・回帰の群 | 「#### 直した後の通過の出力」（exit 0、2 passed と 139 passed） |
| 4・5 | migration 0128、ADR D5 の全行 NULL の根拠、「## 本番への移行」 | 受け入れ条件 4 の grep → exit 0 |
| 6・7 | credential・lease の class と `task_ops::decision` は差分 0、例外は `credential_wait_tests.rs` の 1 行（決定 cred-pin a） | 受け入れ条件 6 の command → exit 0、「#### credential の再開と決定 cred-pin」 |
| 8・9 | test-affected・clippy・fmt | 「#### 子 task の closeout の検査」（3 つとも exit 0） |
| 10・11 | この節（brief の 7 項目、直した箇所〈「### store」「### dispatch」〉、通過の出力、提出時の検査） | `sh scripts/dev/progress-index.sh --check` → exit 0 |
| 12 | 3 つの読み手が `select_work_units` の導出値を読む（`recover_work_unit` は同じ transaction の `with_last_checkpoint_run_id`、`work_unit_continuation_context` は `wu.last_checkpoint_run_id` と `checkpoint_window`、`requeue_work_unit` は `work_units_for` の値）。列・書き込み・旧い `EXISTS`・`last.checkpoint.clone()` は無い。`None` → `Some(run1)` の理由は「### dispatch」の (a)。試験以外に `unwrap()` を足していない | 「#### 子 task の closeout の検査」の grep |

## 未解決

- `planner_budget::review_fail_replan_planner_gets_the_planner_budget` が全体の実行で落ちることがある（この task の範囲外。
  closeout の test-affected では落ちなかった）。
- `celeris-campaign::dagbench_process recovery_notice_continuation_celeris_after_wait` が全体の実行の負荷の下で
  子 process の保険（240 秒）を超えて落ちた（unit dispatch の test-affected。単独と同じ binary の全件では通る。closeout の
  test-affected では落ちなかった。この task の範囲外）。
- （解決済み、2026-12-10）unit store: 列を消す migration の版 128 と、credential の class の試験 `credential_wait_tests.rs` の版 127 の
  固定の衝突。人の決定 cred-pin a でこの 1 行を例外にし、128 に直した（「### store」の「範囲の衝突（解決済み）」）。
- ADR 2026-12-09-wu-continuation-checkpoint D2 の「残る隙間」: replan の後の最初の試行が run の行を書く前に落ち、その後の
  試行が回収されると、replan の前の最も新しい行（`seq` が小さく checkpoint を持つ）が窓に入りうる。閉じるには窓の始まりを
  記録する新しい状態が要るので、この task では足さない。

## 提案

- 版を固定する試験（`assert_eq!(crate::SCHEMA_VERSION, N)` や、新しい DB を巻き戻して古い DB を模す fixture の版の数字）が
  多くの file に散っている。この task では migration 0128 の 1 つで `migrations.rs` のほかに 10 file（credential の class の
  `crates/task-core/src/store/credential_wait_tests.rs`、範囲の外の `delivery.rs`・`cron/store_tests.rs`・`cluster_job/tests.rs`・
  `crates/campaign/src/ops_r1_trace.rs` を含む）に差分が出た。migration を足すたびに、その task と無関係の class（credential など）
  の file に差分が出て、範囲の check と人の決定（今回の cred-pin）が要る。
- 案: 版の固定を 1 か所に集める。`SCHEMA_VERSION` が `migration_registry` の最大の版と一致することを確かめる試験を 1 つだけ
  置き、ほかの試験は数字を書かずに `crate::SCHEMA_VERSION`（巻き戻しの fixture は「1 つ前の版」を返す共通の道具）を使う。
  そうすれば migration を足す task は `migrations.rs` と registry と新しい migration だけを変える。この task では直さない
  （別の task の候補）。
