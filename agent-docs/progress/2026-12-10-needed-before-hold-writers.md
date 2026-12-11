---
title: needed_before の待ちを回収・credential の再開・repair の行にも同じ transaction で当て、dispatch の前の止め直しを撤去する（waited_units も畳む）
tasks: [01M9E8CT4T25MBRKH0XPH7MZWT]
status: done
updated: 2026-12-11
---
# needed_before の待ちを書き込みの transaction の中で当て、dispatch の前の止め直しを撤去する

完了日: 2026-12-11

task 01M9E8CT4T25MBRKH0XPH7MZWT。人（rmaeda）の依頼（2026-12-09 20:34Z、operator が取り次ぎ）で、task 01M9CM3MEY601YK0S9P1311DYG の記録
`agent-docs/progress/2026-12-09-needed-before-hold-paths.md` の「提案」1・2 を実装した。規則と設計は ADR-0079 の「付記（2026-12-10）」
（以下「付記」。番号は付記の 1.〜12.）。WU ごとの記録は `agent-docs/progress/2026-12-10-needed-before-hold-writers/<unit>.md`。
基準は `git merge-base HEAD main`（WU は `$CELERIS_WU_BASE`）。計画は v5（人が 2026-12-11 02:14Z に承認）。

## 結論

- 他の unit の open の決定に指された unit は、unit を書くどの writer の commit の直後にも `ready`・`pending`・`needs_continuation`・`done`
  として記録されず、同じ IMMEDIATE transaction で `blocked(decision)` になる。判定に使う決定の行・events・unit の行は、writer の書き込みの
  transaction の中で読む（付記 1.）。
- store が task_ops を呼べない制約は、`task_ops::decision::hold` が組んだ判定の口（`&dyn Fn`。`instance_register_if` の `admit` と同じ形）を
  store の writer が transaction の中で呼ぶ形で解いた（付記 2.・4. の案 A）。store は決定を解釈しない。
- dispatch の前の止め直し（`rehold_ready`・`ready_holds`、`hold::promotions`）を消した。`grep -rn -e rehold_ready -e ready_holds crates` は 0 件。
- `waited_units` を畳んだ。クラスタ job の終了は通常の遷移（`blocked → needs_continuation`）の後に止めの遷移を積み、解放は止めの遷移の
  `from` だけで job の続きに戻る（付記 6.）。昇格の前に運用者が流す読み取り専用の SQL を「## 本番への移行」に書いた。
- 新しい task・WU の状態、`blocked_reason`、DB の列・migration、event の種類、設定の欄は足していない。本番は変えていない。

## 経路ごとの直し方と理由

「表」は付記 3. の競合の表の行番号。試験の接頭辞は `needed_before_hold_`（表では `_` に略す）。置き場所は「## 直す前の失敗と直した後の通過」。

| 経路 | 表 | 直し方 | 理由 | unit |
|---|---|---|---|---|
| `SqliteStore::recover_work_unit`（孤児・lease の回収・`restart_reconcile`・shutdown） | 1 | 口 `Judge` を省けない引数で受ける。lease の CAS の UPDATE の後に同じ transaction で行を読み直し、回収の遷移と一緒に `judge_hold` に通す。CAS が外れたら口を呼ばない | CAS と checkpoint の導出は store に残し、lease の class を変えない（付記 5.）。規則は `hold` の 1 か所 | fix-port・unify-ops |
| `credential_resume::requeue_work_unit` | 2 | `write_tx` の中の `work_units_judge_node_tx` で節点の unit を読み、読んだ行が `blocked` のときだけ戻し（行き先は読んだ行の `last_checkpoint_run_id`）、`judge_hold` が止めを積む | 別の thread（credential）が決定・replan と交わる。claim・秘密の値・失敗時の claim の返却は変えない | fix-credential・unify-dispatch |
| `review_repair_apply`・`delivery_repair_apply` | 3・4 | `repair_apply` が口を受け、task の遷移と通常の遷移（`pending → ready`、atomic な task では `ExecutionPlanned` v1）の後に repair の行を口に通して書く | 口が読む events に writer が書いた版を含め、解放が commit の後に読む状態と同じ判定にする | fix-repair・unify-ops |
| `Dispatcher::add_integration_repair` | 5 | 統合 WU は transaction の中で読んだ行が `running` のときだけ `pending` に戻し、repair の行はその行の `plan_id`・`seq` で作り、口に通す | 外で読んだ統合 WU の行で replan の持ち越しを書き戻さない | fix-repair・unify-dispatch |
| 解放（回答・取り下げ・訂正・CoS の解放） | 6 | `decision_resolve_apply_tx_at` が口 `resolve` を受け、transaction の中で読んだ材料（`judge_materials_tx`）から `release_rows`・`withdraw_rows` で戻す行を組む。外で組んだ行を書く入口 `decision_resolve_apply`・`decision_resolve_apply_tx` を消した | 読みと書きの間に出た決定を見落として戻す・古い行で書き戻すのを止める。CoS は監査の transaction の中で同じ `apply_plan_tx` を呼ぶ（`cos-audit-same-tx`） | fix-release・unify-read |
| worker の決定（決定を出す側） | 15 | `hold::write_raised` が `work_units_judge_node_tx` の中で読んだ unit に `raised_holds` を当て、決定の要求の後ろに止めの遷移を積む | unit を外で読むと、API の replan・解放の後の行を古い行で書き戻す | fix-decide |
| 採用・replan・tree_adopt（人・CoS・celerisctl・planner） | 11・16 | 採用と replan は store の writer が版を積んだ後に口 `tree_plan::PlanHolds::judge` を通す。replan の遷移の `from` は transaction の中の最後の遷移の行き先に付け替える。`tree_adopt_apply_tx` は昇格の候補を transaction の中で読んだ行に替えて `tree_adopt::Promotions::judge` に通す。CoS の監査の経路も同じ `*_tx` に口を渡す | 決定の行を外で読むと、API の経路どうし（解放を含む）の競合で古い判定になる | fix-adopt・fix-decide |
| replan が書き換える既存の行 | 16 | `execution_plan_replan_tx` は既存の行を id で読み直し、計画の欄・状態・明示の操作（`ReplanUpdate`・`ReplanOps`）だけを当てる。他の欄は読み直した値を書く。状態の CAS は足さず、遷移の付け替えは残す | 人の決定（2026-12-11 01:51Z）。CAS で `InUse` にすると人・CoS の replan が見えない競合で落ちる（付記 11.） | unify-store |
| tick（dispatch gate の昇格・統合の昇格・回答の再開・`settle_external`） | 7〜10 | 外で組んだ遷移は unit の特定と行き先にだけ使い、`hold::write_transitions`・`transitions_build` が transaction の中で読んだ行の状態が `from` と同じときだけ書く。`settle_external` は `judge_promotion`（`pending → blocked` の 1 遷移の形を保つ） | API の答えの後に古い判定で止める（起こしの取りこぼし）・API の採用が出した決定を見ずに `ready` にするのを止める | fix-tick・unify-dispatch・unify-ops |
| クラスタ job の終了 | 12 | `write_cluster_wait_unit` が transaction の中で `blocked(cluster_jobs)` の unit を読み、`blocked → needs_continuation` の後に `judge_hold` の止めを積む。v1 の上限は `blocked(question)` を保ち、回答の再開が止める | 解放を `from` の規則だけにし、`waited_units` を消せる形にする（付記 6. (a)） | fold |
| run の終わり | 14 | `hold::write_run_end` が transaction の中の 1 回の判定で、止めない形と止める形（`run_settlement::run_end_forms`）のどちらかを書く。統合の repair の打ち切り・replan・WU の commit などの副作用はその判定に従わせ、止めたら作った commit を `integration::uncommit` で取り消す | 外の `is_held`・`held_rows` で判定すると、止めた unit を `done` にする・古い行で書き戻す（付記 9.） | fix-settle |
| 子の done の写し（kind task の unit） | 13 | `hold::write_child_mirror` が transaction の中で読んだ `running` の行から写しを組み、待ちがあれば `running → blocked(decision)` にする。子の branch の commit は判定の後に戻す（`integration::uncommit_since`） | 照合の外の読みで判定すると、読みの後に出た決定を見落として `done` を写す（付記 10.） | fix-child |
| 外で読んだ行を書く口の撤去 | 12. | 公開の判定つきの書き込みは出所の決まった writer だけが使う。核 `work_units_apply_judged_tx` は `pub(in crate::store)` にし、判定の材料の読みを `judge_materials_tx` の 1 つにした。replan は読み直した行に計画の欄を当て、遷移の付け替えは残す | store の外から任意の unit の行を判定つきで書く口を無くし、古い行の書き戻しを型で防ぐ | unify-dispatch・unify-ops・unify-store・unify-read |
| 子 task の作成・leaf の dispatch | 17・18 | 変えていない | 同じ transaction で unit の状態を確かめる（`tree_child_create`、`acquire_work_unit_lease` の CAS） | — |

## 直す前の失敗と直した後の通過

直す前の出力は、各 repro の unit が production を変えずに単独で流した結果（それぞれ exit 100。build は通り、試験が落ちる）。直した後は
担当の fix・unify の unit の記録の結果で、提出時の HEAD でもう一度流した結果は「## 証拠」にある。

| 試験（置き場所） | 直す前（assert の要点） | 直した後 |
|---|---|---|
| `_reclaimed_run`・`_credential_resume`・`_review_repair`・`_integration_repair`（task-dispatch `tree_decisions/needed_before_hold_writers.rs`） | 4 つとも exit 100。writer の遷移の後に止めの遷移が無い。例: `left: [(Running, NeedsContinuation, "aborted")]`、`right: [… , (NeedsContinuation, Blocked, "decision")]` | fix-port・fix-credential・fix-repair の後に exit 0（試験の本文は変えていない） |
| `_delivery_repair`（celeris `delivery/tests.rs`） | exit 100。`left: ["planned v1 Repair [\"main\", \"repair-1\"]"]`、`right` に `"repair-1 Ready -> Blocked (decision)"` | fix-repair の後に exit 0 |
| `_race_credential_resume`（`needed_before_hold_race.rs`） | exit 100。読みと書きの間の決定を見落とす: `left: [(Blocked, Ready, "credential_resumed")]` | fix-credential の後に exit 0 |
| `_race_release_answer`・`_race_release_withdraw`（同） | exit 100。答えの直後の y が `Ready`。取り下げの遷移の `from` が古い `Pending`（`right` は `(Blocked, Cancelled, "decision_withdrawn")`） | fix-release の後に exit 0 |
| `_race_decision_hold`（同） | exit 100。止めが決定の書き込みに入らない（止めの `run_id` が `None`。止め直しが書いた） | fix-decide の後に exit 0 |
| `_race_adoption_hold`・`_race_tree_adopt`（task-ops `execution/race_tests.rs`） | exit 100。`(Blocked, Pending, "replan v2")` が直前の遷移の行き先から始まらない。採用の直後の w が `Ready None` | fix-adopt の後に exit 0 |
| `_race_promote`・`_race_after_answer`（`needed_before_hold_tick_race.rs`） | exit 100。`left: [(Pending, Ready, "dependency_ready")]`・`[(Blocked, Ready, "answer")]`、止めの遷移が無い | fix-tick の後に exit 0 |
| `_race_run_end_continuation`・`_run_end_promotion`・`_run_end_done`・`_run_end_repair_untrusted`、`_race_child_done`（`needed_before_hold_settle_race.rs`） | 5 つが exit 100。x が `NeedsContinuation`、b に `pending → blocked` が 2 つ、x・t が `Done`、repair の WU が `Done` で `IntegrationRepairExhausted` が書かれる。`_run_end_done_held` は直す前も通る | fix-settle・fix-child の後に 6 つとも exit 0 |
| `_race_<w>_stale` の 6 つ（`needed_before_hold_stale.rs`、task-ops `external_deps_tests.rs`） | 6 つとも exit 100。replan が `superseded` にした行を古い行で `Ready` に書き戻す（`left: Some(Ready)`・`right: Some(Superseded)`）。統合 WU の `plan_id` が v1 に戻る | unify-dispatch・unify-ops の後に exit 0 |
| `_race_replan_stale`（task-ops `execution/replan_stale_tests.rs`） | exit 100。hook が作り直した子の id を replan が外の行の値で書き戻す | unify-store の後に exit 0 |
| `_cluster_job_end`・`_cluster_job_v1_limit`（task-dispatch `tests/cluster_job_wait.rs`） | 2 つとも exit 100。`left: [(Blocked, Blocked, "decision")]`（`right` は `[(Blocked, NeedsContinuation, "cluster_jobs_finished"), (NeedsContinuation, Blocked, "decision")]` と `[(Blocked, Blocked, "cluster_jobs_timed_out")]`） | fold の後に exit 0 |

- 直す前の出力の全文は WU の記録（`repro-writers.md`・`repro-delivery.md`・`repro-race.md`・`repro-tick.md`・`repro-settle.md`・
  `repro-stale.md`・`repro-fold.md`・`unify-store.md`）にある。
- `_reclaimed_run` は、前の task の試験（回収の後に tick を回し、止め直しの後を見ていた）を、`recover_work_unit` の直後を見る形に書き直した。
- 競合の試験は sleep・壁時計を使わず、試験の build だけの hook（`BEFORE_REQUEUE_WRITE`・`AFTER_WORKER_DECISIONS_READ`・`AFTER_REPLAN_READ`・
  `AFTER_ADOPT_READ`・`BEFORE_PROMOTE_WRITE`・`BEFORE_ANSWER_RESUME_WRITE`・`AFTER_RUN_END_HOLD_READ`・`AFTER_CHILD_DONE_HOLD_READ`・
  `BEFORE_INTEGRATION_PROMOTE_WRITE`・`BEFORE_INTEGRATION_REPAIR_WRITE`・`BEFORE_SETTLE_WRITE`）で読みと書きの間に別の書き込みを挟む。
  v1 の上限は注入時計で越える。

## 受け入れ条件との対応

- 0（5 つの writer の試験と出力）: 上の表の 1〜3 行目（writer ごとに直す前の exit 100 と直した後の exit 0）。どれも commit の直後に
  `blocked(decision)` と止めの遷移を見る。
- 1（止め直しの撤去と ADR）: 「## 消したもの」。`grep -rn -e rehold_ready -e ready_holds crates` は 0 件（「## 証拠」）。ADR-0079 の付記
  （2026-12-10）が付記（2026-12-09）10. を置き換え、2. と 4.（案 A〜G）に store が task_ops を呼べない制約の解き方と理由、5. に lease・
  credential・store などの高 risk の class の変更と担当 unit がある。新しい状態は足していない（付記 8.）。
- 2（`waited_units`）: `decision::release_rows` に `waited_units` は無い。クラスタ job の終了は通常の遷移の後の止めで、`_cluster_job_end` と
  既存の `cluster_wait_decisions_*` の試験が答えの後に `needs_continuation` に戻ることを確かめる。「## 本番への移行」に SQL・期待・扱いがある。
- 3（変わらない挙動）: 既存の `needed_before_hold_` の試験（`needed_before_hold.rs`）、回答・取り下げ、self の止め（`_self_continue_unchanged`）、
  関係の無い unit の dispatch の試験は assert を変えずに通る。各試験は `assert_replay_is_clean`（task-ops は `assert_replay`）で replay の一致を
  確かめる。repair の行の replay の差は待ちの規則と関係しない基準からの差で、「## 未解決」に書いた。
- 4（提出時の検査）: 「## 証拠」。
- 5（本番と範囲）: 「## 本番を変えていないことと、触れていないもの」。

## 消したもの

- dispatch の前の止め直し: `hold::rehold_ready`、`hold::ready_holds`、`hold::promotions`（`ready_holds` を消すと `dependency_promotions` の別名に
  なるので関数ごと消し、dispatch gate は `dependency_promotions` を呼ぶ）、`dispatcher/work_units.rs` の `rehold_ready` の呼び出し、`hold.rs` の
  module doc の止め直しの説明（remove-rehold）。
- 書き込みの判定から呼ばれなくなった外の判定: `hold::after_answer`・`hold_promotions`・`held_rows`（remove-rehold）、`decision::holds_unit`・
  `job_end_target`（fold）。`held_unit_ids` は `is_held`（子 task の作成の候補選び）だけが使うので非公開にした。
- `decision::waited_units`、`release_rows` の `waited` の引数と「`from` が `blocked` のときの `needs_continuation`」の分岐、`Release::Answer.waited`
  （fold）。
- 外で組んだ行を書く入口: `SqliteStore::decision_resolve_apply`・`decision_resolve_apply_tx`（fix-release）。`work_units_apply_judged_tx` の公開
  （unify-ops で `pub(in crate::store)`）。
- 文書: `docs/architecture-map.md` の決定の待ちの行から止め直しの説明と消えた関数の名を消した（closeout）。docs に `rehold_ready`・`ready_holds`・
  `waited_units` の語は残っていない。

## 足していないもの

新しい task・WU の状態、`blocked_reason`、DB の列・表・index・migration、event の種類、設定の欄、新旧の切替、fallback（口を省ける writer、
「念のため」の止め直し）、新しい lock・thread、dispatch の直前の照合（付記 8.）。足した port は store の writer の口の引数（crate の中の API）
だけで、wire・HTTP・CLI の欄は無い。

## 本番への移行

運用者が昇格の前に流す（worker は本番の DB を読まない）。config・daemon・本番の DB の書き換えは無い。

1. 本番の DB に旧い形の行（unit が `blocked(decision)` で、最後の `blocked` への `WorkUnitTransitioned` の `from` が `blocked`、最後の run が
   `waiting`）が残っていないことを読み取り専用で確かめる。DB の path は repo の根（`~/workspace/agent-platform`）で `lib.sh` を source して
   `SD_DB` を読む（selfdeploy の script と同じ解決）。SQL は fold の試験 `needed_before_hold_legacy_job_hold_sql` の `LEGACY_JOB_HOLD_SQL` と同じ文。

   ```sh
   cd ~/workspace/agent-platform
   DB=$(bash -c '. scripts/selfdeploy/lib.sh; printf %s "$SD_DB"')
   sqlite3 "file:$DB?mode=ro" <<'SQL'
   SELECT w.task_id, w.key
   FROM work_units w
   WHERE w.status = 'blocked' AND w.blocked_reason = 'decision'
     AND (SELECT json_extract(e.json, '$.from') FROM events e
          WHERE e.task_id = w.task_id
            AND json_extract(e.json, '$.type') = 'work_unit_transitioned'
            AND json_extract(e.json, '$.work_unit_id') = w.id
            AND json_extract(e.json, '$.to') = 'blocked'
          ORDER BY e.id DESC LIMIT 1) = 'blocked'
     AND (SELECT r.status FROM runs r WHERE r.work_unit_id = w.id
          ORDER BY r.started_at DESC, r.seq DESC LIMIT 1) = 'waiting';
   SQL
   ```

2. 期待する結果: 0 行。
3. 行があったとき: その release を昇格しない。行の unit は、この release で解放すると `needs_continuation` でなく `ready` か `pending` に戻り、
   job の wait の続き（前置き）を失う。今の release のまま、行の unit を止めている決定に答えるか取り下げる（旧い規則で `needs_continuation` に
   戻る）。もう一度 SQL を流して 0 行を確かめてから昇格する。答えられない決定が残るなら人に回す。
4. 昇格は人が GUI の「リリース」画面から行う。

## 本番を変えていないことと、触れていないもの

- この task の run は本番の DB・config・release・daemon に触れていない（本番の host の操作は上の手順として書いただけ）。
- goal-loop の task 01M9297Q5X48W0KRTP7Q02MFMS とその子孫の branch・決定・WU、ADR 2026-12-09-worker-decision-reask の D3・D4 に触れていない。
  `git diff --name-only $(git merge-base HEAD main) HEAD | grep -E '2026-12-09-worker-decision-reask|goal'` は出力なし（exit 1）。差分の path は
  `crates/`・`agent-docs/adr/0079-recursive-task-decomposition.md`・`agent-docs/adr/2026-11-21-cluster-job-wait-worker-decisions.md`・
  `agent-docs/progress/2026-12-10-needed-before-hold-writers*`・`docs/architecture-map.md` だけ。

## 変更

- `adr: ADR-0079 付記（2026-12-10）— 判定を書き込みの transaction の中で行う形と全経路の競合の表、cluster job の ADR の D2・D3 に置き換えの注記`
- `repro-writers: 4 writer の直後を見る needed_before_hold_ の再現の試験（直す前に落ちる）`
- `repro-delivery: 配送の repair と credential の再開の競合の needed_before_hold_ 再現の試験（直す前に落ちる）`
- `fix-port: 判定の口を store の書き込みの transaction に置き、recover_work_unit に当てる`
- `fix-credential: credential の再開の書き込みを判定つきの書き込み（write_tx の中で judge_hold）に替える`
- `fix-repair: review・配送・統合の repair の行を、通常の遷移の後に同じ transaction で判定の口に通して書く`
- `repro-race: 解放・決定を出す側・採用・replan・tree_adopt の競合の needed_before_hold_race_ 再現の試験（直す前に落ちる）`
- `fix-adopt: 採用・replan・tree_adopt の止めを store の書き込みの transaction（CoS の監査を含む）の中で口に通して判定する`
- `fix-release: 回答・取り下げ・訂正・CoS の解放の判定を書き込みの transaction の中（decision_resolve_apply_tx_at の口）に移し、外で組んだ行を書く入口を消す`
- `repro-tick: tick の昇格と回答の再開の競合の needed_before_hold_ 再現の試験（直す前に落ちる）`
- `fix-tick: tick の昇格・回答の再開・統合の昇格・settle_external を判定つきの書き込み（transaction の中で決定を読む）に替える`
- `fix-decide: 決定を出す側の止めを、決定の書き込みの transaction の中で読んだ unit で判定する（work_units_judge_node_tx と hold::write_raised）`
- `repro-settle: run の終わりと子の done の写しの止めの判定の競合の再現の試験（試験の build だけの hook を worker_finish.rs・tree_units.rs に置く）`
- `fix-settle: run の終わりの止めを書き込みの transaction の中の 1 回の判定にし、…`（件名の後半は WU の記録）
- `fix-child: 子の done の写しの止めを写しの書き込みの transaction の中で判定し（hold::write_child_mirror）、子の branch の commit をその判定に従わせる`
- `repro-stale: 外で読んだ unit の行を書き戻す 6 つの writer の needed_before_hold_race_<w>_stale 再現の試験（直す前に落ちる）`
- `unify-dispatch: credential の再開・統合の repair と昇格・tick を transaction の中で読んだ行から書く`
- `unify-ops: settle_external を transaction の中で読んだ行から書き、判定つきの書き込みの核を store の中に閉じる`
- `unify-store: replan が書き換える既存の行を transaction の中で読み直した行に計画の欄・状態・明示の操作だけを当てて組む`
- `unify-read: 解放の材料の読みを judge_materials_tx に寄せ、核を呼ぶ writer の doc に行の出所を書き、ADR-0079 付記に公開の判定つきの書き込みの一覧を足す`
- `repro-fold: クラスタ job の終了と v1 の上限の止めの再現の試験（直す前に落ちる）`
- `fold: クラスタ job の終了の止めを通常の遷移の後の止めにし、release_rows の waited_units を消す`
- `remove-rehold: dispatch の前の止め直し（rehold_ready・ready_holds）を消す`
- `closeout: 進捗の本体・architecture-map の決定の待ちと回収の行・ADR-0079 付記の担当 unit を最後の計画に合わせる`
- 各 unit の repo health・範囲の check の直しと進捗の WU file の commit は、WU の記録に件名がある。

closeout の変更（コードは変えていない）:
- `docs/architecture-map.md`: 決定の待ちの行から止め直しの説明と消えた関数（`hold_promotions`・`after_answer`・`ready_holds`・`rehold_ready`）を消し、
  書き込みの transaction の中で判定する形（`judge_hold`・`work_units_judge_node_tx`・`judge_materials_tx` など）と付記（2026-12-10）、試験の file を
  書いた。孤児 run の回収の行に、`recover_work_unit` が同じ transaction で止めを積むことと試験を足した。
- ADR-0079 の付記（2026-12-10）: 3. の表の「直す unit」の欄を、最後の計画でその行の writer を変えた unit に合わせた（1・3・4 に unify-ops、
  2・5・7〜9 に unify-dispatch、6 に unify-read、7 に remove-rehold、10 に unify-ops、11 に fix-decide、16 に unify-store）。「直す unit の分け方」に
  段 unify の分担を足した。5. の store・credential・worker-finish の class に担当 unit を書き、events の class の `store/events.rs` の読みの寄せ
  （fix-port）を書いた。7. の `promotions` の扱いを remove-rehold の実際（関数ごと消した）に合わせた。各 class の担当は、基準からの差分の
  path を class の正規表現に当て、その path を変えた commit の件名の unit で確かめた（lease の class は fix-settle の `run_settlement` だけ）。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

提出時の HEAD は件名「integrate wu/remove-rehold (phase remove)」の上に closeout の文書の変更を載せた作業ツリー（この節の記録の前）。
closeout はコードを変えていない。

- `bash scripts/dev/test-affected.sh` → exit 0。「試験対象の変更なし（docs のみ等）」。`repo-health: mode=full`（基準は `git merge-base HEAD main`）
  `verdict=pass exit=0`（fail_grade 0・new 0・worsened 0・existing 742）。`repo_health_gate: all checks passed`。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `python3 scripts/dev/check-architecture-map.py` → exit 0（`OK: 1163 件のパスを確認した`）。
- `grep -rn -e rehold_ready -e ready_holds crates | wc -l` → 0。`grep -rn -e rehold_ready -e ready_holds -e waited_units docs | wc -l` → 0。
  `grep -c waited_units crates/task-ops/src/decision.rs` → 0。
- `cargo nextest run -p task-dispatch -p task-ops -p task-core -p celeris -p task-api --no-fail-fast -E 'test(/needed_before_hold_/) | test(/judged_write_/) | test(/cluster_wait_decisions_/)'`
  → exit 0（`66 tests run: 66 passed`）。上の表の再現の試験・既存の `needed_before_hold_` の試験・`judged_write_`・`cluster_wait_decisions_` を含む。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変えた path は `agent-docs/adr/0079-recursive-task-decomposition.md`・この file・
  `docs/architecture-map.md` の 3 つ。
- 全 crate の試験（変えた crate と逆依存の crate）は、この WU の基準ではコードの差分が無いので test-affected が流していない。コードの最後の
  変更（remove-rehold）の WU の HEAD では `bash scripts/dev/test-affected.sh` が exit 0（`7306 tests run: 7306 passed`、web の tsc -b と
  `Tests 777 passed`）だった（`remove-rehold.md`）。統合の後の HEAD での全体の結果は integrate-close の検査に任せる。

## 未解決

- `crates/task-ops/src/tree_adopt.rs` の doc 2 か所（`Promotions::judge` の doc と `apply_plan_adoptions` のコメント）が、消した
  `hold::hold_promotions` の名を残している（remove-rehold の「未解決事項」）。挙動の変更は無い。closeout はコードを変えない範囲なので直していない。
- replay（`task_ops::replay`）は daemon が足した repair の行を作らない（基準からの差。待ちの規則と関係しない）。repair の試験は
  `assert_replay_is_clean_but_repair` でその欄だけを許す。
- replan の読みと書きの間に統合の repair が統合 WU の `depends_on` に repair の key を足すと、replan は外の行から組んだ依存で書く（付記 11. の
  「残る隙間」。試験では未確認）。
- `cargo clippy --workspace --all-targets -- -D warnings` は task-core の lib test の 5 件の lint で落ちる（remove-rehold の記録。repo の検査は
  `--all-targets` を付けない）。

## 提案

1. `tree_adopt.rs` の上の doc 2 か所を「`hold::judge_promotion` と同じ規則」「依存の解放は決定を読まない（`hold::dependency_promotions`）」に直す。
2. 付記 11. の残る隙間（replan と統合の repair の依存の競合）を、直す前に落ちる試験を置いてから直す（unify-store の「提案」）。
3. replay が daemon の足した repair の行を作るようにする（別の task。repair の試験の replay の例外を消せる）。
