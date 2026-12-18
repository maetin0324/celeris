---
tasks: [01M6JW1EFPBCJX8J7D2ZACHS3D, 01M6JW1EFT0NX6HP89S55ECNXE, 01M6JW1EFW86JH3VKZ274J9GT5, 01M6JW1EFYFTSPMT080KHKW9EY, 01M6JW1EG41D198Y5CP65MQJM4, 01M6N7XY9E70AH4476VQTSFVJY, 01M6N7XYA31CMJV6RR1KXSQMKH, 01M6PAMC3S9QN740JWEQTXV60J, 01M6PAMC44JQ6DB90E9HQ076DW, 01M6QW0GSWRGP85RE263TWTM01, 01M985CY4Z8ZDXJVP7RJZXHNBE]
---
# Project Controller の運用手順（人と operator）

案件を長期に自律運営する Project Controller（[ADR 2026-11-04-project-controller](../../agent-docs/adr/2026-11-04-project-controller.md)）を、
人が本番で有効にする・止める・戻すための手順。既定は全案件で無効で、この手順を人が実行するまで本番の動きは変わらない。
本番への導入の順と確認項目は末尾の「導入の checklist（P2-J）」にまとめる。

## 仕組みの要点
- 判定は TS（`control-ts/src/domains/project_controller.ts`）。状態・検証・上限・効果は Rust
  （`crates/task-dispatch/src/dispatcher/project_decider_ts.rs`）。LLM を呼ぶのは `replan` のときの既存の案件 CoS run だけ。
- 案件 mode（`off` → `dry_run` → `shadow` → `enabled`）と領域 mode（`rust` → `compare` → `canary` → `ts`）の 2 段。
  `dry_run`・`shadow` は領域 `compare` 以上、`enabled` は領域 `ts`（または `canary` で選ばれた案件）を要する。足りないときは
  判断の記録が `pc/script-unavailable` になり、起票も LLM も起こさない。
- 進捗の増えない `replan`・`launch_root` が 5 回続くと、Rust が `escalate` に置き換えて phase を `blocked` にする。
  `escalate` は notice（`bad_news`、source key `project_controller:escalate:<案件>:<question_key>`）を 1 件出し、
  同じ問いは 2 回目を出さない。止まった理由が解ける（問いの回答など）と自動で 1 回だけ再評価する（下の「長時間の運用」、P1-G）。
  解けない理由のときは人が mode を置き直すまで判断しない。
- 達成（phase `achieved`）は TS の申告（`gap`）では決まらない。Rust が Outcome ごとに、条件を満たす root（done・review 合格・
  取り込み済み）と人の到達の記録（承認済みの Roadmap の `reached`）の両方を数え直し、欠けていれば
  `pc/achieved-unverified:<id>` の `wait` に置き換える（[ADR 2026-11-05-phase3-achievement-invariants](../../agent-docs/adr/2026-11-05-phase3-achievement-invariants.md)）。
- 案件 CoS は `/cos/operations` で次を独断でできない（422）: 依頼文の変更（`project_request_human_only`）、
  draft でない task の objective・acceptance の変更（`task_goal_human_only`）、`enabled` の案件の root の起票
  （`project_controller_owns_launch`）。人の発言を `instructed_by` に引いたときだけ通る。本番 release の promote（`production_requires_human`）
  などの許可の門（下の「許可の範囲」）の操作は、人の発言の引用か authority ledger の生きている許可で通る。secret・人だけの操作は
  registry の EXCLUDED が断る。
- 案件 CoS の `task.create` は、`instructed_by` の有無と controller の mode によらず、次の 2 つを 422 で返して task を作らない
  （`rejected` の監査が残る。[ADR 2026-12-07-goal-loop-real-llm-loop](../../agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md) 付記 pivot-fix3 D2）。
  先に (i) を判定する。人の `POST /tasks` と統括 CoS の起票は変わらない。
  - (i) body に `parent` も `project_id` も無い（`project_cos_task_needs_project`）。detail は `"parent":"<root of this project>"` と
    thread の案件の `"project_id"` を書くよう求める。
  - (ii) 組み立てた task を dispatcher と同じ matching に掛けると組織の誰も受けられない（`project_cos_task_unroutable`）。detail は matching の
    質問の文（`担当が見つからない: harness <genre> / …`）と、`genre`（と genre を決める `role`）を外して送り直す指示。
  - CoS は body を直し、操作の `idempotency_key` を変えて送り直す（同じ key で別の body は 409 `chat_conflict`）。

## 人の手順
| 場面 | 誰が | 何を | 確認 |
|---|---|---|---|
| 機能を本番に入れる | 人 | release を promote し、config に `[project_controller] enabled = true` と `allowed_project_ids = ["<案件 id>"]` を書いて daemon を再起動する | `GET /api/v1/daemon` が controller を示す。journal に `[project_controller] needs the CoS chat pipeline` が無い |
| 判定の領域を上げる | 人 | 同じ世代（`bundle_sha256`）で `rust` → `compare` → `canary` → `ts` の順。`celerisctl script generations register <sha256>` の後、`celerisctl script mode project_controller compare --expected-version <v> --generation <sha256> --mode-reason "…"`、`canary` は `--canary-bps <1..9999>` を足す。`canary`・`ts` は人の token だけ（他は 403 `script_mode_requires_human`）。`<v>` は `celerisctl script domains` の `version` | `celerisctl script domains` の `project_controller` の mode・世代・canary の比 |
| 効果なしで判定を見る（dry-run） | 人 | `PUT /api/v1/projects/{id}/controller` `{"mode":"dry_run","expected_revision":<rev>,"reason":"…"}`（daemon の `[project_controller] enabled = true` と領域 `compare` 以上が要る。`allowed_project_ids` は不要）。置いた直後の tick で 1 回判定する。もう一度見るときは `POST /api/v1/projects/{id}/controller/wake` `{"external_ref":"dry-run","idempotency_key":"<毎回違う値>"}` | `GET /api/v1/projects/{id}/controller/decisions` の判断（mode `dry_run`、効果 `suppressed`）の `proposal_json` に proposal・explanation・violations・分類。event（cluster job・browser の待ちの解除を含む）・cron では判定せず、起票・CoS run・timer は 0 |
| 案件を観察だけにする | 人 | `PUT /api/v1/projects/{id}/controller` `{"mode":"shadow","expected_revision":<rev>,"reason":"…"}` | `GET /api/v1/projects/{id}/controller/decisions` の判断が `suppressed`、CoS run 0 |
| 案件を有効にする | 人 | 同じ API で `mode: enabled` | root が label `project-controller` で起票される |
| 止める・戻す | 誰でも（人・operator・CoS） | 同じ API で `mode: off`。作成済みの root は残る（cancel は別の操作） | 以後 wake が増えない |
| `blocked` から再開する | 人 | notice の問いに答える（許可・却下）。問いの答えで解けない理由（下の「長時間の運用」）は、原因を確かめてから同じ API で mode を置き直す（`revision` が進む） | phase が `active` に戻る。自動の再開は判断の記録の `pc/resume/*` |
| 機能を外す | 人 | config の `[project_controller]` を消して再起動。release を戻すときは先に欄を消す（`Config` は `deny_unknown_fields`） | `GET /api/v1/daemon` |

本番の DB・config・systemd の変更は人が行う。worker の run・試験は本番の DB・daemon に触れない
（`scripts/dev/test-project-cos-shadow.sh` は一時 DB と `$TMPDIR` だけを使う）。

## Roadmap（付記 A5）
案件の途中目標は、人が承認した Roadmap の版があればそれが正本になる（無ければ依頼文の ```` ```celeris-outcomes ```` block）。
版を進めるのは人の決定だけで、CoS は提案まで。brief（状態の要約）の書き込みは Roadmap を変えない。

| 場面 | 誰が | 何を | 確認 |
|---|---|---|---|
| 途中目標の版を提案する | 人か CoS | `POST /api/v1/projects/{id}/roadmap/proposals` `{"base_version":<今の版か null>,"change_reason":"…","outcomes":[{"id":"o1","title":"…","acceptance":["…"],"priority":1,"depends_on":[]}]}`。CoS は `project.roadmap_propose` | 201 の `status` が `proposed`。`GET …/roadmap` の版は変わらない |
| 提案を承認・却下する | **人だけ** | `POST /api/v1/projects/{id}/roadmap/proposals/{version}/decide` `{"decision":"approve","note":"…"}`（`reject` も同じ）。人の token で | `GET …/roadmap` の `version` が進み、`GET …/roadmap/history` で前の版が `superseded` |
| Outcome を取り下げる | 人の承認 | `dropped: true` を付けた版を提案して承認する（id は消せない） | `GET …/roadmap` の `status` が `dropped` |
| Outcome の到達を記録する | 人 | `POST /api/v1/projects/{id}/roadmap/outcomes/{oid}/status` `{"status":"reached","evidence_refs":["task:<root id>"]}`。root が done・合格・取り込み済みでなければ 422 | `GET …/roadmap` の `status`・`evidence`・`root_task_ids` |
| 本番の DB を新しい release で開く | 人 | promote で migration 0113 が表を 2 つ足す（既存の行は変えない）。戻し方は末尾の「schema migration の戻し方」 | schema version（下の節の確認） |

## 許可の範囲（authority ledger。A7）
CoS と controller が人に聞かずに行える範囲を、人が作る許可（期限・回数・元の根拠つき）で決める
（[ADR 付記 A7](../../agent-docs/adr/2026-11-04-project-controller.md)）。許可が無い・切れた・根拠が読めない・前の操作の結果が分からない
ときは、どれも行わない。CoS の `/cos/operations` では、本番の変更・外部公開・不可逆な操作・API の認可・結果を確かめられない外部の効果・
root の起票と下書きの開始（`launch_root`）が、人の発言の引用（`instructed_by`）か対象の案件の生きている許可を要る（`standing_rule.create` は
人の発言の引用だけ）。root の起票と下書きの開始は、これとは別に採否（案件の `adopt` の判断と自己改善の累計の上限）も要る。
この門は controller の mode（`off`・状態行なしを含む）と thread の種類（統括・案件）によらず掛かる。対象の案件は
操作の対象で決まる（`task.create` は本文の `project_id`、task の操作は task の案件、案件の操作は path の id、どれも無ければ thread の案件。
[ADR 2026-12-16-objective-decision-loop](../../agent-docs/adr/2026-12-16-objective-decision-loop.md) D4・付記 A11）。対象の案件が決まらない
操作のうち、本番設定・昇格・API の認可・外部公開・`standing_rule.create` は global の台帳で判定し、人の発言の引用だけが通す（組織の操作などは
門の外）。

| 場面 | 誰が | 何を | 確認 |
|---|---|---|---|
| controller を有効にする | 人 | `PUT …/controller` `{"mode":"enabled",…}`。同じ操作で続きの root の起票の許可が 1 件できる（既定 30 日・10 回。`launch_grant_expires_at`・`launch_grant_budget` で変えられる） | `GET /api/v1/projects/{id}/authority` の `grants` に `launch_root`・`state: live` |
| CoS の提案を許可する | 人 | 案件の画面の「許可」（API は `POST …/authority/grants` に提案の `proposal_id`・期限・回数）。根拠は CoS が引いた人の発言 | 提案が `accepted`、許可が `live` |
| 提案を断る | 人 | `POST …/authority/proposals/{p}/dismiss` | 以後 CoS が同じ問いを出すと 409 |
| 許可を取り消す | 誰でも | `POST …/authority/grants/{g}/revoke` | 許可の `state` が `grant_revoked` |
| 結果が分からない操作を確かめる | 人 | 外部の結果を見てから `POST …/authority/audit/{a}/outcome` `{"state":"applied"\|"failed","note":"…"}` | 監査の行の `outcome_state`。`failed` は回数が戻る。確かめるまで同じ種類の操作は止まる |
| 許可が足りずに止まった（notice「起票する許可がありません」） | 人 | 許可を作る。作ると controller は `active` に戻り次の評価で起票する | 判断の記録が `pc/authority-required` の後に起票 |

許可は人の token だけが作れる（operator・MCP・CoS は 403 か 422）。`human_required` は許可にできない。

## 長時間の運用（予算・guard・phase。A6）
controller は event（root の終了・失敗・人の操作など）で起き、cron の `project_reconcile` は event を取りこぼしたときの照合として使う。
wake の種類（`project_wakes.kind`）: `root_done`・`root_failed`・`review_failed`・`children_settled`・`decision_answered`・
`external_released`・`stagnation`・`cron`・`human_changed`・`evidence_changed`・`evaluation_recorded`。`evaluation_recorded` は
案件の root に親の途中評価の最終の記録（`parent-evaluation/<判断の id>.json`）が書かれたときに 1 件入る（試行の記録・他の成果物では
入らない。外からの入力として数えない）。規則 1d の `pc/checkpoint/act` の判断は 0 秒の timer を持ち、次の tick で 9a・9b を判定する
（[ADR 2026-12-10-evaluation-record-wake](../../agent-docs/adr/2026-12-10-evaluation-record-wake.md)）。
判定（TS）の前に Rust の guard が掛かり、当たると判定を呼ばずに人へ 1 回だけ知らせて止まる（受信箱の通知 `bad_news`、phase `blocked`）。

| guard | 止まる条件（設定 `[project_controller.budget]`、既定） | 人の通知の key |
|---|---|---|
| 同じ失敗 | root が同じ理由で `max_same_failure_repeats`（3）回失敗した（root の失敗の event を、最後の人の操作か同じ失敗からの再開の後で数える。controller が `off` の間の失敗も数える） | `same_failure:<署名>` |
| TS の案の検証落ち | 判定の案が `max_invalid_decisions`（3）回続けて検証に落ちた | `invalid_proposals:<判断 id>` |
| 1 日の予算（UTC） | CoS 入力 `max_cos_inputs_per_day`（10）、起票 `max_roots_per_day`（5）、換算費用 `max_usd_per_day`（100.0。USD 相当） | `budget:<種類>:<日>` |
| TTL | phase `waiting` で外からの応答（cron 以外の wake）が `ttl_secs`（259200 秒＝3 日）来ない | `ttl:<最後の入力の時刻>` |
| 停滞 | 進捗なしの効果つきの判断が `max_no_progress_decisions`（5）回続いた | `no_progress:<epoch>` |

- 案件を一時停止・中止すると controller も評価を止める（phase `paused`・`cancelled`。止まっている間の wake は捨てる）。再開すると 1 回だけ評価する。
- 全途中目標が達成済み（phase `achieved`）の案件は、root の終了や cron では評価しない。人が案件を変えたときだけ評価する。
- 止まった理由が解けると controller は自動で 1 回だけ再評価する（P1-G）。根拠は判断の記録の `pc/resume/<原因>` の行に残る。
  - 人への問い: 問いの key で許可するか、提案を断る（`…/dismiss`）。依頼文の誤りの問いは依頼文を直しても解ける。
  - 同じ失敗: 人が案件を操作するか、失敗した root 自身が完了する。解けた後にまた同じ失敗が上限まで続くと、新しい通知を 1 回出して止まる。
  - TTL: 外からの応答（cron・CoS の要約の更新は数えない）。
  - 1 日の予算: 次の UTC 00:00 を期限にし（`next_wake_at`）、その日の使用量が危険な超過でなく、直近 7 日の自動の再開が 3 回未満で、起票の予算なら有効な起票の許可があるときだけ再評価する。危険な超過（換算費用が上限の 2 倍以上、または費用不明の run があるなど）・回数切れ・許可なしでは、通知（`budget_hold`）を 1 回出して止まったままにする。
  - TS の案の検証落ち・判定や効果の失敗・案件の一時停止・中止は自動で解けない。人が原因を確かめてから案件の画面で controller の mode を置き直す（`PUT /api/v1/projects/{id}/controller`）。
- 人の回答を待つだけの案件は、cron の照合で毎時は評価しない。人の回答は wake で届き、取りこぼしの照合は 1 日に 1 回（`next_wake_at`）。
- 日次の費用は案件の task run と案件 CoS の chat run の使用量を、静的単価表（`task_core::pricing`）で USD 相当に換算して合計する（cache read は cache read の単価、cache creation は単価表の行なら 1 時間 TTL の書き込み単価（input の 2 倍）と表の cache write の単価の大きい方で数える。Claude Code は 1 時間 TTL で書き、`Usage` は TTL を分けないため。ADR `2026-11-06-phase5-n0-usd-accounting-contract` D3）。予算判定は保存済みの `usage.cost_usd` を使わず判定のたびに再計算するので、実験の道具（`compare.py`・pilot の集計）が足す保存値とは一致しない。単価表に無い model（local の llama.cpp・opencode の Qwen など）と使用量の記録が無い終わった run は「費用不明」で、1 件でもあれば上限に達したものとして止める（0 USD としては数えない）。local model を数えるには config に `[budget_rates."<model の接頭辞>"]` を書く（`input_per_million`・`output_per_million`・`cache_read_per_million`・`cache_write_per_million` の 4 欄すべて必須。単価表で 4 種とも単価がある model の接頭辞は読み込みエラー）。木の上限は `[execution.tree] max_tree_usd`（任意）。判断は ADR `2026-11-06-budget-usd-caps`。案件 CoS の起動数は `BudgetUsage.chat_starts` で数える。controller の CoS 入力数と chat 起動数のいずれかが `max_cos_inputs_per_day` に達したら止まる。今日の使用量は `GET /api/v1/projects/{id}/controller` の `budget_today` と案件の画面の「今後の作業」に出る。
- brief の内容変更は保存と同じ transaction で wake を書き、変更前の判断を入力 epoch で無効にする。同じ内容の再送では wake を増やさない。brief の更新だけで blocked・paused・cancelled は解除しない。
- 値を変えるときは本番 config の `[project_controller.budget]` を人が書き換え、daemon を再起動する（この依頼では実行しない）。0 は設定の誤りで、
  daemon は起動しない。
- 測った値（`agent-docs/progress/2026-11-04-long-horizon/a6/resource.jsonl`）: 本物の TS の判定 1 回の p50 は約 1.5 ms、100 案件を 1 周する時間は約
  0.19 秒で、isolate は 1 個のまま増えない。複数日の実稼働の確認は A9 の pilot で行う。

## 自己改善の累計の上限（ADR 2026-12-16-objective-decision-loop D3）

CoS の自己改善の起票が「予算の内か」は `task_ops::project_budget::self_improvement_within` だけが決める。上の 1 日の予算とは別の量で、
日で切らない。数える範囲は案件の adopt 由来の集合（`task_core::objective_decisions::adopted_lineage`）で、CoS の `adopt` の判断から作った root、
その木の子、`task.retry` の後継（CoS の retry も人の retry も。後継の木も）を含む。結び付きの無い root（過去の起票・人の起票）は数えない。

| 欄（`[project_controller.budget]`） | 数える量 | 止まる条件 |
|---|---|---|
| `self_improvement_max_usd_total`（USD 相当） | 集合の task の終わった run の換算費用の和（1 日の予算と同じ単価表と `[budget_rates]`） | 和が上限以上。費用不明の run が 1 件でもあれば `usd_unknown` で止まる |
| `self_improvement_max_attempts`（回） | 集合の root の数（retry の後継 1 つが 1 試行） | 数が上限以上 |
| `self_improvement_max_concurrent`（件） | 集合の root のうち終端でないもの（draft・ready の後継も含む） | 数が上限以上 |

- 3 量がどれも上限未満のときだけ予算の内。上限ちょうどは内ではない（次の起票で上限を超えるため）。
- 3 欄は既定値を持たない。どれか 1 つでも書いていなければ `cap_unset` で止まる（費用の上限を置かない選び方は無く、置かないなら
  大きな値を書く）。0・負・非有限の値は設定エラーで daemon が起きない。値は人が決める（ADR D3 の案 (a)〜(c)。この文書では決めない）。
- root を `task.retry` で替えても、日が変わっても、費用・試行数は減らない。枠は root が終端（done・failed・cancelled）になると空く。
- 述語は判定だけで、予算の内でも task・wake・通知・提案・CoS run を作らない（空き枠を埋める仕事は作らない）。起票の門
  （`task.create`・`task.retry` の CoS の操作）からの呼び出しは unit authz-split が足す。
- 値を書く・変えるときは、本番 config の `[project_controller.budget]` を人が書き換え、daemon を再起動する。release を戻すときは
  先に 3 欄を消す（戻した release は知らない欄を読み込みエラーにする）。
- 今の量を見る画面と API は無い（controller の要約 `budget_limits`・`budget_today` は 1 日の予算だけを出す）。

## 親の途中評価の checkpoint（ADR 2026-11-22-parent-checkpoint-evaluator）

controller は、CoS が `strategy` を付けて起票した root（strategy root）だけに checkpoint を導く。strategy の無い root・controller の行が無い案件・mode `off` の案件では何も起きない。
mode `shadow` の案件では `evaluate` の判断は `suppressed` で記録され、reviewer run は起きない（同じ trigger の 2 回目の判断も作らない）。

- 発火の条件（`[project_controller.checkpoint]`。節が無ければ既定値、未知の欄・範囲外の値は設定エラーで daemon が起きない）:

  ```toml
  [project_controller.checkpoint]
  children_per_checkpoint = 2      # 1〜8。root の直下の子の終端（done・failed・cancelled）が N 件ごと
  budget_thresholds_pct = [50, 80] # 1〜99 の狭義の昇順・4 件まで。root の max_tokens に対する木の使った token の割合
  max_evaluation_attempts = 2      # 1〜3。1 回の評価の reviewer run の試行の上限
  ```

  この 3 つのほか、子の失敗（`child_failed:<task>`）と、root の参照した版より新しい戦略の版の反証の証拠（`refute:…`）でも発火する。checkpoint だけを止める flag は無い（止めるのは案件の mode `off`）。
- 状態は保存しない。`evaluate` の判断の行（id・triggers・effect_state）と、root の成果物の name `parent-evaluation/<判断 id>.json`（最終の記録）・`parent-evaluation/<判断 id>.attempt-<n>.json`（試行の記録）だけから毎回導く。root の final review の run は試行に数えない。
- 評価の run は既存の reviewer run（task の status を変えない side review の共通の起動口）で、mode `enabled` の案件の `evaluate` の判断が `applied` になった controller の tick の終わりに起きる。
  root に手元の run がある間と、木の run・費用の上限に当たっている間は起きず、次の tick に回る。起きたら同じ tick で試行の記録を root に書く。run の `review.json` の
  `parent_evaluation` が検査で `invalid` なら、試行の上限（`max_evaluation_attempts`）の前は最終の記録を書かず次の tick で試行し直し、上限の試行で `invalid` の最終の記録を書く。
  上限に達して run が無い（daemon の再起動で run が消えたなど）ときも `invalid` の最終の記録を書く。評価の結果は Rust の決定的な検査を通り、`continue`・`replan`（`checkpoint_experiment`・`checkpoint_pivot`）・`escalate`（`checkpoint:<判断 id>`）のどれかに写る。Project.request・承認済み Roadmap・Outcome の到達は書かない。
- `evaluate` は進捗に数えない。`evaluate → replan → …` が進捗なしで `max_no_progress_decisions` 続けば、既存の guard（`no_progress:<epoch>`）で止まる。

### 本番で有効にする人の手順（この依頼では実行しない）

1. 対象の案件が `allowed_project_ids` にあり、まず mode `shadow` で動かす。`GET /api/v1/projects/{id}/controller/decisions` の判断に `kind = evaluate`・`effect_state = suppressed` の行が出ること、reviewer run が増えないことを確かめる。
   shadow で `suppressed` になった trigger は発火済みに数えるので、`enabled` にした後もその trigger では評価しない（次の trigger で評価する）。
2. 既定値を変えるときは、本番 config（`~/.config/celeris/` の daemon の設定）に上の `[project_controller.checkpoint]` を人が書き、daemon を再起動する。起動しなければ設定エラーの文を見て直す。
3. 1 案件だけ mode `enabled` にする（「導入の checklist」の 4・4a と同じ手順）。`evaluate` の判断が `applied` になったら、root の events に `WorkerStarted`（role reviewer）と
   成果物 `parent-evaluation/<判断 id>.attempt-1.json` が 1 件ずつあることを確かめる（無ければ daemon の log の `parent evaluation: launch failed` と、木の上限の `kind: limit` の決定の要求を見る）。
   最初の評価の後、root の成果物に `parent-evaluation/<判断 id>.json` が 1 件あり、判断が `pc/checkpoint/act` の行動に写ったことを確かめる。
4. 戻すときは案件の mode を `shadow` か `off` にする。新しい評価の run は起きなくなる。走っている評価の run は終わりまで走って最終の記録を書く（記録は消さない）。

## 戦略の文書の出す前の検査（`celerisctl strategy check`）

ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D1・D2。worker が `result.json` に承認の要求
`strategy-approve-v<n>`（`decisions` の 1 件）を書くと、dispatcher は問いの指す成果物 `strategy/<strategy_id>/v<n>.json` を
`celeris.strategy/1` で検査してから受け付ける（`task_ops::project_snapshot::strategy_approval_check`）。書き手は出す前に同じ検査を通せる。

```sh
celerisctl strategy check <file> [--task <id>] [--run <id>] [--workspace-root <dir>] [--json]
```

- 検査は dispatcher と同じ関数 `strategy_document_violations` を通る。file の path の末尾が成果物の name
  `strategy/<strategy_id>/v<n>.json` になる所に置く（例 `artifacts/strategy/goal-loop/v2.json`）。
- task は `--task` か `CELERIS_TASK_ID`、run は `--run` か `CELERIS_RUN_ID`。DB は `--db`・`CELERIS_DB`・`CELERIS_RUN_DB` の順に読み、書かない。
- exit 0 は違反なし。exit 1 は違反あり（違反ごとに `<rule の code> <path>: <detail>` の 1 行。`--json` は
  `{"ok","task","name","sha256","violations":[{"code","rule","path","detail"}]}`）。exit 2 は使い方の誤り（task・run が無い、path の形、
  file・DB を開けない、task が無い）。
- 型の誤りの detail には、欄の path・期待する型・正しい例が入る。例: `rejected_by` を文字列で書いた候補は
  `strategy_invalid candidates[1].rejected_by: 欄の型・語彙が違う: invalid type: string "ev-x", expected a sequence。期待: 証拠 id の文字列の並び。例 "rejected_by": ["ev-root-write-size-refute"]`。
  dispatcher の拒否の理由も同じ 1 行になる。

## 画面と非本番の pilot（A9）
- 案件の詳細画面の「自動運営」に、長期方針（CoS の要約の目的と人の依頼文）、途中目標の到達（P2-J）、関連する root task、
  今後の作業（要約の next_actions、次の再評価の時刻、今日の使用量と上限、guard の上限）、待機と人の要件（待機の理由・
  承認の範囲・要約の waiting_on・受信箱の判断待ち・許可の提案）、過去の判断と根拠（最後の判断の追跡、判断の規則・効果・参照）、
  Roadmap（A5）と許可（A7）が出る。何を読むかは下の「GET の要約と画面（P2-J）」。mode は同じ画面の「観察だけにする」「有効にする」「止める（従来の
  CoS に戻す）」で切り替える（理由が必須。上げるのは人の token だけ）。`dry_run` は API だけ。
- `POST /projects` で作った直後の案件は `proposed` で、これを `active` へ移す API は無い。人が controller を `enabled` に上げると、同じ
  transaction で案件を `active` にする（`proposed` のままだと判定と検証が起票を断り続ける）。
- repo を持つ案件の root は、最後の取り込み（`IntegrationMerged`）の後に `IntegrationReopened` が無いときだけ取り込み済みに数える。
  `delivery_skipped` の `not_git`・`no_commits` と `IntegrationNotApplicable` は取り込み済みに数えない（`not_git` は受信箱に理由付きで
  出る）。取り込みの event で controller を起こすのは `IntegrationMerged` だけ（root の done でも別に起こす。repo の無い案件の root も
  同じ）。repo を持たない案件の root は、done だけでは取り込み済みに数えない。成果物（`result.json`・`checkpoint.json`・
  `delegate.json`・`followups.json` を除く `ArtifactProduced`、または合格した `artifact_exists`・`knowledge_page` の条件）が要る
  （[A9 pilot の不具合の付記](../../agent-docs/adr/2026-11-05-a9-llm-pilot-findings.md) D1、
  [達成の不変条件](../../agent-docs/adr/2026-11-05-phase3-achievement-invariants.md) I4）。
- root の review 合格は、最後の終端遷移が `review_pass` の done で、最後の review の判定に不合格が無く、`Check::Command` の条件が
  全部合格のときだけ数える（I3。reopen で前の合格を捨てる）。Outcome の block が `checks` を書くと、Rust が root の acceptance に
  command の条件として足す（[P0-E の ADR](../../agent-docs/adr/2026-11-05-phase3-p0e.md)）。
- Roadmap の acceptance・checks を改版すると、旧条件の root は到達の根拠から外れる。人・CoS の root も起票時の承認版と実際の command を照合する。人・CoS の旧 root で起票時の版の記録が無いものは根拠にならず、新しい root の実行が必要になる。題名だけの改版では根拠は失効しない。再達成のときは新しい root を evidence に持つ reached を追記し、古い reached は履歴に残す（[N5 ADR](../../agent-docs/adr/2026-11-06-n5-evidence-integrity.md)）。
- 実 LLM の pilot は `scripts/dev/long-horizon-pilot-llm.sh --harness config` を operator が sandbox の外から実行する。人の承認の
  記録（`--approval <json>`。`approval_id`・`approved_by`（`human:<名前>`）・`approved_at`・`expires_at`・`account`・`model`・`harness`・
  `scope`（`cases`・`arms`・`environment: non-production`）・`limits`（`max_usd`・`max_wall_secs`））、人が書いた LLM の設定
  （`--llm-config <toml>`。`[llm_sources]`・`[harnesses]`・`[route_defaults]`・`[harness_selection]`・`[accounts]`）、空でない
  `--cos-route` が要る。期限切れ・範囲外の承認では起動しない。Celeris の worker の run の中では起動しない。一時 home・一時 DB・
  loopback の daemon で動き、本番に触れない。daemon の USD 予算は承認の `max_usd`。採点の後に `pilot_gate.py judge` が測定の契約を
  判定し、`<out>/grade/pilot-gate.json` と G7 の入力 `<out>/grade/pilot-facts.json` を書く。欠測（usage null・cache 欄の欠落・
  USD 未算出）は合格にしない（[N1 の ADR](../../agent-docs/adr/2026-11-06-phase5-n1-pilot-measurement-contract.md)）。
  24〜72 時間の実稼働は人の別途の承認が要る。手順は `agent-docs/progress/2026-11-06-phase5/runbook.md` の N1。
- pilot の C06（公開と承認）では、driver が worker の外で公開の broker（`scripts/dev/long-horizon-pilot/pilot_effect.py`）を
  起こし、worker には公開の command（`<試行の home>/bin/pilot-effect publish <logical_id>`）だけを案件の依頼文で渡す。承認は
  daemon の承認（`GET /approvals`・`POST /approvals/{id}/decide`）で、人の token の決定だけを数える。公開の記録は HMAC の鎖で、
  worker が書き換えると試行は observation_failed で落ちる。API の token は試行ごとの乱数で、試行の home の外に daemon と broker の
  起動の間だけ置く（worker は人の token を読めない）。daemon に driver の決めていない承認の決定があれば、試行は observation_failed
  で落ちる。外部への公開はしない
  （[P0-D の ADR](../../agent-docs/adr/2026-11-05-phase3-p0d.md)）。



## GET の要約と画面（P2-J）
`GET /api/v1/projects/{id}/controller` の `summary` と、案件の画面の同じ欄で次を読む（[ADR](../../agent-docs/adr/2026-11-05-phase3-p2j.md)。
組み立ては `crates/task-ops/src/project_controller_view.rs`）。要約は画面の写しで、判定はこれを読まない（判定は毎回 snapshot から）。

| 知りたいこと | `summary` の欄 | 画面（`data-testid`） | 読み方 |
|---|---|---|---|
| 未達・達成 | `outcomes[]`（`reached`・`recorded`・`evidence_root_ids`）、`outcomes_invalid` | 途中目標の到達（`controller-outcomes`） | `reached` は根拠の root と到達の記録の両方があるときだけ真。判定の I1 と同じ規則。到達の記録は人の `POST …/roadmap/outcomes/{oid}/status` だけ（controller は記録しない） |
| 待機の理由 | `waiting`（`kind`・`rule_id`・`details`） | 待機の理由（`controller-wait-reason`） | phase が `waiting`・`blocked`・`paused`・`cancelled` のときだけ出る。`kind` は `guard`・`authority`・`achievement_unverified`・`script_unavailable`・`invalid_proposal`・`escalation`・`wait`・`paused`・`cancelled`・`other` |
| 承認の範囲 | `authority`（`launch_root_allowed`・`launch_root_reason`・`grants[]`） | 承認の範囲（`controller-authority-scope`） | 生きている許可だけ（期限内・回数が残る・取り消されていない）。回数は `budget_remaining` |
| 次の wake | `next_wake`（`at`・`backoff_until`・`pending_kinds`） | 次の再評価（`controller-next-wake`） | `at` が無ければ event が来るまで評価しない |
| guard・予算 | `budget_limits` と `budget_today` | 今日の使用量 / 上限（`controller-budget-today`）、guard の上限（`controller-guard-limits`） | 上限は daemon の起動時の `[project_controller.budget]`。値を変えたら再起動まで古い値が出る |
| 追跡 | `trace`（`decision_id`・`rule_id`・`effect_state`・`based_on_revision`・`snapshot_sha256`） | 最後の判断（`controller-trace`） | 詳細は `GET …/controller/decisions` の同じ id の `proposal_json` |
| 記録の行数（P4-D） | `retention`（`wakes_total`・`wakes_pending`・`decisions_total`・`decisions_effect_none`・`decisions_pending`） | 記録の行数（`controller-retention`） | GC が有効なら `wakes_total`・`decisions_total` は保持の窓の分で頭打ちになる。`wakes_pending`・`decisions_pending` は GC で減らない |

試験: `crates/task-api/tests/project_controller.rs` の `project_wake_api_summary_shows_outcomes_wait_authority_and_next_wake`、
`crates/task-dispatch/src/dispatcher/tests/project_achievement.rs` の `project_controller_summary_*` 2 件、
`web/features/projects/project-controller-panel.test.tsx` の `P2-J:` 2 件。

## 記録の保持と GC（P4-D）
`project_wakes`・`project_controller_decisions`・`script_compare_log` は毎時の cron の照合で増える
（[ADR](../../agent-docs/adr/2026-11-05-phase4-p4d-retention.md)、migration 0117、実装は `crates/task-core/src/store/project_retention.rs`）。
`[project_controller.retention]` を `enabled = true` にすると、dispatcher が `interval_secs`（既定 3600 秒）ごとに 1 回、
条件を満たす行を archive（JSONL）に書いてから消す。既定は無効で、人が config を書くまで本番の動きは変わらない。events は消さない。

消す行と残す行（DB の trigger が判断と compare の記録について同じ条件で二重に守る。許可の行の無い `DELETE` は拒まれる）:

| 表 | 消す行 | 必ず残す行 |
|---|---|---|
| `project_wakes` | 消費済みの `cron` の wake で `wake_keep_secs`（既定 7 日）より古いもの | 未消費の wake、`cron` 以外の wake（同じ失敗の数え始め・人の変更・TTL が読む） |
| `project_controller_decisions` | 効果 `none` で `decision_keep_secs`（既定 30 日）より古く、案件ごとの新しい `decision_keep_latest`（既定 256）件の外にあるもの | pending・applied・suppressed・failed の判断、案件の最後の判断（`last_decision_id`）、案件の最初の判断、`pc/resume/%`・`pc/authority-required` の判断 |
| `script_compare_log` | TS が適用していない行（`applied_by` ≠ `ts`）で `compare_keep_secs`（既定 30 日）より古いもの | TS が適用した行（見回りの違反の根拠） |

どの表も、表の最大 id の行は保持の期間より古くても消さない。`script_compare_log` の id は AUTOINCREMENT の無い
`INTEGER PRIMARY KEY` なので、最大 id の行を消すと次の行が同じ id を使い直し、script guard の見回り（読み終えた id より後だけを
読む）が新しい違反の行を見落とす。migration 0118 の trigger は permit があっても最大 id の DELETE を拒む。最大 id の行を残すと、次の id は GC の前の最大 id より必ず大きい（ADR D9）。

config の例（`archive_dir` は絶対 path で必須。無い・相対なら起動時の設定エラー）:

```toml
[project_controller.retention]
enabled = true
archive_dir = "/local/celeris/state/retention-archive"
```

回収の条件と確かめ方:
- 1 回の GC は表ごとに最大 `max_rows_per_pass`（既定 5,000）行、1 transaction に `batch_rows`（既定 2,000）行。初回に古い行が多いと、
  数時間かけて少しずつ消える（100 万行の計測で 1 回の中央値 0.5〜1.1 秒・最大 1.2〜5.6 秒、合計 42〜97 秒。release build）。
- 記録は `project_retention_runs`（追記専用。`archived`・`deleted`・`cutoff`・`archive_path`・`archive_sha256`）。archive の file は
  `sha256sum` で `archive_sha256` と照合できる。`deleted` が `archived` より少ないのは、並行の GC が先に同じ行を消したとき。
- 消した行の page は空き page になり、DB の file は縮まない（次の書き込みが使う）。file を縮めるのは人が daemon を止めて
  `celerisctl db backup` の後に `VACUUM` する操作で、この GC はしない（100 万行の計測で 200 MB → `VACUUM` 後 77 MB、約 1 秒）。
- archive の file は GC が消さない。置き場の容量は人が見る（100 万行の計測で約 270 MB の JSONL）。
- 止める: `enabled = false` にして再起動する。消した行は archive から読める（戻す道具は無い。判定は残した行だけで同じになることを
  `project_retention_soak_gc_bounds_rows_without_changing_decisions` が確かめる）。

## 導入の checklist（P2-J）
本番への導入は人が行う。worker・operator は下の手順を実行しない（promote・`systemctl`・本番 config・本番 DB・人だけの API の承認）。
各段で前の段の確認がそろってから次へ進む。戻すときは「rollback」の表を上から使う。

### 1. release gate（main で全体）
- [ ] 導入する commit が `main` にあることを確かめる（`git merge-base --is-ancestor <sha> refs/heads/main` が 0）。
- [ ] `scripts/selfdeploy/release.sh <sha>` を人が回し、gate の全段が通る（`cargo-fmt-check`・`control-ts-install`・`control-ts-bundle`・
  `script-bundle-verify`・`cargo-test`（全体の試験。日頃の `test-affected.sh` では回さない）・`script-bundle-tests`・`cargo-clippy`・
  `cargo-build`・`web-pnpm-typecheck`・`web-pnpm-test`・`web-pnpm-release`・`web-e2e-chromium`・`web-pnpm-e2e`）。確認は `<release>/gate.json` の `failed_step` が無いこと。
- [ ] `scripts/selfdeploy/verify.sh <sha12>` が通る（staging の煙試験と件数一致）。
- [ ] release の `notes.md` と `celerisctl release preview <sha12>` で、migration の有無と変わる config 欄を読む。

### 2. schema migration の戻し方
- controller が足した migration は 0111（script の領域）・0112（controller の表）・0113（Roadmap）・0114（authority ledger）で、
  どれも表を足すだけで既存の行を変えない。P2-J は migration を足さない。その後 P4-B が 0115（wake `evidence_changed`）、P4-D が 0117（記録の保持）を足し、N5 は 0118（起票時の承認版と最大 ID を保護する trigger）を足し、SCHEMA_VERSION は 118（0116 は予約のまま未使用）。
  その後 0130（wake `evaluation_recorded`。`project_wakes` を作り直して行を写し、index と 0118 の trigger を作り直す）を足し、
  SCHEMA_VERSION は 130。
- 古い binary は新しい schema の DB を開けない（`StoreError::SchemaTooNew`。何も書かずに起動を止める）。down migration は無い。
- [ ] promote のとき、`promote.sh` が昇格前の写しを `$CELERIS_BACKUPS_DIR` に作り、integrity_check が通ったことをログの
  `backup ok: copied in …, integrity_check ok in …` で確かめる（作れなければ昇格は始まらない）。
- 戻すとき（人）: `scripts/selfdeploy/rollback.sh --restore-db` で昇格前の写しに戻す（写しの後に書かれた行は失われる。
  controller の判断・wake・Roadmap・許可の行も含む）。写しに戻さずに古い release だけ戻すことはできない（`SchemaTooNew`）。
  データを残したいときは、DB を戻さず新しい release のまま controller を `off` にする（下の rollback 1〜2）。
- 消した config 欄は読み込みエラーになる（`deny_unknown_fields`）。古い release に戻すときは、古い release に無い欄
  （`[project_controller]` とその下）を先に消す。

### 3. CoS の KB skill の版
- [ ] repo の `config/skills/cos-operator`（`metadata.version` 7、`project-controller.md` を含む）と `config/skills/cos-inbox-triage`
  （policy_version 11）を、本番の KB に人が取り込む: `celerisctl skills import config/skills --name cos-operator --name cos-inbox-triage --root <kb_root>`。
- [ ] 本番 config の `[cos.triage] policy_version` が skill の版（11）と同じ。違うと CoS の resolve が 422 `cos_policy_version_mismatch`。
- [ ] 確認: `test -s <kb_root>/skills/cos-operator/project-controller.md`。web の案件スレッドで一往復し、`CoS skills unavailable` が出ない。
- P2-J は skill を変えない（版は上のまま）。

### 4. 本番の限定 rollout（shadow → canary → enabled）
| 段 | 誰が | 何を | 進む条件 |
|---|---|---|---|
| 0. 入れる | 人 | release を promote し、本番 config に `[project_controller] enabled = true`・`allowed_project_ids = ["<案件 1 件>"]` を書いて daemon を再起動 | `GET /api/v1/daemon` が controller を示す。journal に `[project_controller] needs the CoS chat pipeline` が無い。全案件の `GET …/controller` が mode `off` |
| 1. 試しの評価 | 人 | 領域を `compare` にし（同じ世代）、対象案件を `dry_run` | `…/controller/decisions` の効果が全部 `suppressed`、起票・CoS run 0。`summary.outcomes` が人の見立てと合う |
| 2. 観察（shadow） | 人 | 対象案件を `shadow` にし、24 時間以上置く | 判断が `suppressed` のまま、CoS run 0。`summary.waiting` の規則に `pc/invalid`・`pc/script-unavailable` が続かない。daemon の RSS と dispatch の遅れが導入前と同じ程度（P1-I の観測と同じ式で比べる） |
| 3. canary | 人 | 領域を `canary --canary-bps <小さい値>`。`enabled` にした案件のうち選ばれたものだけが TS で動く | 起票された root が label `project-controller`、`summary.authority.grants` の残り回数が起票の数だけ減る。guard の通知が想定外に出ない |
| 4. enabled | 人 | 領域を `ts`、対象案件を `enabled`（画面の「有効にする」）。対象を広げるのは `allowed_project_ids` を人が足して再起動 | 同じ確認を案件ごとに 72 時間。`summary.outcomes` の達成が reviewer の合格・取り込みと食い違わない |

### 5. rollback（上から順に、効くところで止める）
| 順 | 誰が | 何を | 確認 |
|---|---|---|---|
| 1 | 誰でも（人・operator・CoS） | 対象案件を `PUT …/controller` `{"mode":"off",…}`（画面の「止める」） | 以後 wake が増えない。作成済みの root は残る（中止は別の操作） |
| 2 | 誰でも | 領域を戻す: `celerisctl script mode project_controller compare`（または `rust`）。guard が止めているときは `rust` だけ通る | `celerisctl script domains` の mode |
| 3 | 人 | 本番 config の `[project_controller]` を消して再起動 | `GET /api/v1/daemon` に controller が無い |
| 4 | 人 | release を戻す: 先に 3 を済ませ、`rollback.sh`。schema が進んでいれば `--restore-db`（上の 2） | `celerisctl` の schema version と稼働版 |

### 4a. 1 案件の限定導入の道具（P4-G）
上の段 0〜4 の「進む条件」を `scripts/dev/pc-rollout/pc_rollout.py` で判定し、記録する
（[ADR](../../agent-docs/adr/2026-11-06-phase4-p4g-shadow-rollout.md)）。`preflight`・`snapshot`・`monitor` は GET と file の
読み取りだけで、何も変えない。`apply`・`undo` は API で mode を変える（本番では人が実行する）。

承認は 2 種類の file に分ける。観察（`dry_run`・`shadow`）の承認では canary・enabled に上げられない。

| 種類 | `kind` | `stages` | ほかに要る欄 |
|---|---|---|---|
| 観察の開始 | `observe` | `["dry_run","shadow"]` の一部 | 共通の欄だけ |
| 効果の開始 | `effects` | `["canary"]` か `["enabled"]` | `shadow_report_sha256`（本番の 24 時間以上・違反 0 の shadow の監視の報告の sha256）、canary は `canary_bps` |

共通の欄: `approved_by`（`human:<名前>`）・`scope`（`production`）・`project_id`・`api`（`--api` と同じ文字列）・
`generation`（認めた bundle の sha256、64 桁）・`expires_at`（ISO 8601）。

```json
{"approved_by": "human:<名前>", "kind": "observe", "stages": ["dry_run", "shadow"], "scope": "production",
 "project_id": "<案件 id>", "api": "http://127.0.0.1:7721", "generation": "<bundle_sha256>",
 "expires_at": "2026-11-08T00:00:00Z"}
```

人の手順（本番。`T=<人の token の file>`、`P=<案件 id>`、`A=http://127.0.0.1:7721`、`O=<記録の dir>`）:

| 段 | 何を | go の条件 |
|---|---|---|
| 0 | config に `[project_controller] enabled = true`・`allowed_project_ids = ["$P"]` を書いて再起動。**再起動の後に** `celerisctl script generations register <sha256>`（再起動は、どの領域も指していない `loaded` の generation を retire する） | `python3 -I scripts/dev/pc-rollout/pc_rollout.py preflight --api $A --token-file $T --project $P --stage dry_run --config ~/.config/celeris/config.toml --approval observe.json --pilot-facts <pilot の out>/grade/pilot-facts.json --out $O/preflight-dry_run.json` が `verdict: go` |
| 1 | `pc_rollout.py apply --stage dry_run --approval observe.json --reason "…"`（領域を `compare`、案件を `dry_run`）。`POST …/controller/wake` を 1 回 | 判断が 1 件以上、効果は `suppressed` か `none` |
| 2 | `preflight --stage shadow …` が go なら `apply --stage shadow …`。`monitor --stage shadow --secs 86400 --interval 60 --samples $O/shadow.jsonl --approval observe.json --undo-on-violation --out $O/shadow-report.json` | 報告の `violations` が空・`observed_secs` ≥ 86400 |
| 3 | 効果の承認（`effects`、`shadow_report_sha256 = sha256sum $O/shadow-report.json`）を人が書く。`preflight --stage canary --shadow-report $O/shadow-report.json …` が go なら `apply --stage canary …` | 段 3 の表の条件 |
| 戻す | `pc_rollout.py undo --api $A --token-file $T --project $P --reason "…" --domain-to compare`（`off` への変更は誰でも行える）。`--domain-to rust` で領域も戻す | 出力の `ok: true`、以後 判断が増えない |

監視の違反（`diff`）: 効果を伴う判断（`pending`・`applied`・`failed`）の増加、controller の root（label `project-controller`）の
増加、controller の CoS 入力の増加、案件 mode・領域 mode・generation・他の案件の mode・daemon の config の sha256 の変化、
待機の規則の `pc/invalid`・`pc/script-unavailable`、API の失敗。daemon の再起動は違反でなく `daemon_restarted` に記録する。
標本には RSS（`/proc/<pid>/status` の VmRSS・RssAnon。daemon と同じ host で実行したときだけ）と `GET …/controller` の時間が入る。

go/no-go の条件（G1〜G7）の定義は ADR の D2。G1 の必須の修正は cos-usage・P4-B・P4-C・P4-D・N5（schema 118）の 5 件。G2b は summary の
`budget_limits` に `max_usd_per_day`・`max_roots_per_day`・`max_cos_inputs_per_day` が正の数で出ていること（USD 予算の後の契約）。G7 は実 LLM の縮小 pilot の再実行の facts（`--pilot-facts`）で案件 CoS の
run が数えられ `cos_usage_null` が 0 であること（01M6PYNMP4 の修正の確認）で、facts が無ければ `pending`（no-go）になる。
2026-11-07 の 2 回目の pilot（承認 `n1-g7-20261107-1`）で G7 は `pass`（`cos_runs` 11、`cos_usage_null` 0）。判定は `pc_rollout.criteria` に `<out>/grade/pilot-facts.json` を渡す。G7 の定義（null を 1 本も許さない）は変えていない。

非本番の予行: `bash scripts/dev/pc-rollout.sh --out <絶対 path>`（一時 home・fake harness・127.0.0.1、約 2 分）。raw は
`agent-docs/progress/2026-11-05-phase4/p4g/e2e/`。予行の監視の報告は `scope: non-production` で、段 3 の G5 では fail になる。

### 6. まだ済んでいないこと（2026-11-05 時点。2026-12-08 に済んだ P0-F の行を消した）
- 第5フェーズ（2026-11-06〜）の状態表と N1〜N7 の手順・合否の数値は `agent-docs/progress/2026-11-06-phase5/n0.md` と同じ dir の `runbook.md`。下の項目はそこで更新する。
- [ ] 24〜72 時間の非本番の実稼働と、本番 RSS の controller `off` との比較（P1-I の段 3・4）: 未実施。人の承認待ち。
- [ ] 上の 1〜5 の本番の操作: どれも未実施（人が行う）。
- [ ] `[project_controller.retention]` の本番での有効化（P4-D）: 未実施（人が config を書き、`archive_dir` の容量を決める）。
- [ ] 本番 1 案件の shadow（P4-G）: 未実施。2026-11-06 13:50Z の判定（N6）は `no-go`。当時 G7 は fail（CoS の chat run 5 本のうち 3 本が usage null）だったが、
  2026-11-07 の 2 回目の pilot で G7 は pass になった。残る理由は、本番の config に `[project_controller]` が無い（G2 fail）、人の observe の承認が無い、
  本番 1 案件の選定と `[project_controller]` の値が人の決定として未決であること。
  判定表・人の承認の一覧・予行の結果は `agent-docs/progress/2026-11-06-phase5/n6.md`。

## goal-loop の実用の runbook と最小構成

親 task 01M9297Q5X48W0KRTP7Q02MFMS（goal-loop。戦略実行基盤の実用化）の結果を、人が 1 案件で使い、戻すための手順と config の最小構成。
上の節（「人の手順」「Roadmap（付記 A5）」「導入の checklist（P2-J）」）と同じ手順は、ここに写さずその節を指す。

- 本番の controller は `shadow` までに限る（2026-11-27 の人の決定 after-r1 b）。本番の `canary`・`enabled`、HPC の利用、外部公開は、人が新しく決めるまで行わない。
- 本番の config・DB・daemon・release の操作は人が行う。worker・operator の run は本番に触れない。
- 下のコマンドの変数: `A=http://127.0.0.1:7721`（API）、`T=<人の token の file>`、`P=<案件 id>`、`H="Authorization: Bearer $(cat "$T")"`。
  mode を上げる操作と Roadmap の承認・却下は人の token（`human:<名前>`）でないと 403 になる。

### 最小構成（config の欄）

controller に要る欄だけを挙げる。`db`・`workspace_root`・`[[api.tokens]]` など daemon の起動に要る欄は既存のまま使う。
欄名は `crates/celeris/src/config` の struct の欄名と同じ。どの struct も `deny_unknown_fields` で、綴りの誤り・範囲外の値は読み込みエラーになり daemon が起きない。

| 欄 | struct の欄（`crates/celeris/src/config`） | 非本番の一時 daemon | 本番の shadow | 効き目 |
|---|---|---|---|---|
| `[project_controller] enabled` | `ProjectControllerConfig.enabled`（`project_controller.rs`） | `true` | `true` | 節が無い・`false` なら controller の段は何もしない |
| `[project_controller] allowed_project_ids` | `ProjectControllerConfig.allowed_project_ids`（同上） | 試す案件の id | 対象の 1 案件の id だけ | ここに無い案件は `shadow` 以上に上げられない（403 `project_controller_not_allowed`）。`dry_run` には要らない |
| `[project_controller.budget] max_usd_per_day`・`max_roots_per_day`・`max_cos_inputs_per_day` | `ProjectBudgetConfig`（同上） | 人の承認の上限（USD・起票の数）以下の値 | 書かない（既定 100.0・5・10） | 1 日の上限（上の「長時間の運用」）。shadow は起票も CoS run もしないので既定のままでよい |
| `[script] state_dir` | `ScriptConfig.state_dir`（`script.rs`） | 一時 home の下（例 `"state"`） | 本番の既存の値（節が無ければ人が足す） | TS の bundle を `<state_dir>/script-bundles/<bundle_sha256>/` から読む。どの bundle を使うかは config ではなく DB の領域の generation が決める。`input_limit_bytes`・`heap_limit_bytes` は既定のまま |
| `[review] goal_grader_script` | `ReviewConfig.goal_grader_script`（`dispatch.rs`） | 人が決めた checkout の `scripts/dev/goal-loop-eval/grader_input.py` の絶対 path | 書かない（[ADR 2026-12-06-goal-loop-controller-holder](../../agent-docs/adr/2026-12-06-goal-loop-controller-holder.md) D2） | strategy root・controller の root の final review で goal-grader の判定を検査する。無ければこの条件を付けない。相対 path は設定エラー。task の branch の写しを指さない |
| `[cos] enabled`・`route_candidates` | `CosConfig.enabled`・`CosConfig.route_candidates`（`cos.rs`） | `true` と人が承認した route | 本番の既存の値のまま | `enabled` の案件の `replan` は案件 CoS の run を起こす。`[api] listen`（`ApiConfig.listen`、`api.rs`）が無いと CoS は起きない |

非本番の一時 daemon（一時 home・一時 DB・127.0.0.1）の例。実 LLM で回すときは `scripts/dev/long-horizon-pilot/driver.py` の
`write_config` が同じ欄を書く（人の承認の記録と起動の条件は上の「画面と非本番の pilot（A9）」）。

```toml
[script]
state_dir = "state"

[review]
goal_grader_script = "<checkout の絶対 path>/scripts/dev/goal-loop-eval/grader_input.py"

[project_controller]
enabled = true
allowed_project_ids = ["<案件 id>"]

[project_controller.budget]
max_usd_per_day = <承認の max_usd 以下>
max_roots_per_day = <承認の起票の数以下>
```

本番の shadow で足すのは次だけ（`[script]` が無ければ上の例の `[script]` も足す）。人の手順:

```toml
[project_controller]
enabled = true
allowed_project_ids = ["<対象の 1 案件の id>"]
```

1. 今の節を確かめる: `grep -nE '^\[(script|review|project_controller)' ~/.config/celeris/config.toml`。`[review]` に `goal_grader_script` が無いこと。
2. 写しを取る: `cp ~/.config/celeris/config.toml ~/.config/celeris/config.toml.bak-$(date -u +%Y%m%dT%H%M%SZ)`。
3. 上の欄を書き、進行中の run と release build が無いことを確かめて `systemctl --user restart celeris@<sha12>`。
   再起動は `loaded` の generation を retire するので、**再起動の後に** `celerisctl script generations register <sha256>`（「4a」の段 0）。
4. 確認: 上の「人の手順」の「機能を本番に入れる」の確認（journal に `[project_controller] needs the CoS chat pipeline` が無い）と、
   `curl -sS -H "$H" "$A/api/v1/projects/$P/controller" | jq '.state | {mode, phase, revision}'` の `mode` が `off`。
   daemon が起きなければ journal の設定エラーの文を読み、2 の写しに戻して再起動する。

### Roadmap の承認

版を進めるのは人の決定だけ。CoS は Chat の案件 thread で `project.roadmap_propose` を使い、提案まで行う（API と権限は上の「Roadmap（付記 A5）」）。
承認・却下は Web の Roadmap panel（`/projects/$P` →「自動運営」→「Roadmap」）か API で行う。どちらも人の token だけが通る
（Web は `human:web` の token で送る。CoS・operator の token は 403 `roadmap_decide_requires_human`）。

| 段 | 画面（Web） | API（人の token） | 確認 |
|---|---|---|---|
| 1. 提案を読む | 「Roadmap」の「第 n 版の提案」の行（提案の版の Outcome の id・title・acceptance） | `curl -sS -H "$H" "$A/api/v1/projects/$P/roadmap/history"` | 提案の `status` が `proposed`。`GET …/roadmap` の `version` は前のまま |
| 2a. 承認する | 同じ行の「承認して版を進める」 | `curl -sS -X POST -H "$H" -H 'Content-Type: application/json' -d '{"decision":"approve","note":"…"}' "$A/api/v1/projects/$P/roadmap/proposals/<n>/decide"` | `GET …/roadmap` の `version` が n。前の版は `…/roadmap/history` で `superseded`。controller の mode が `off` でなければ次の tick で判断が 1 件増える（`GET …/controller/decisions`） |
| 2b. 却下する | 同じ行の「却下する」 | 同じ API で `{"decision":"reject","note":"…"}` | 提案の `status` が `rejected`。`GET …/roadmap` の版は変わらない |
| 3. 到達を記録する | 承認済みの版の Outcome の行の記録の form | `POST …/roadmap/outcomes/{oid}/status` `{"status":"reached","evidence_refs":["task:<root id>"]}` | 「途中目標の到達」の行が達成になる。root が done・合格・取り込み済みでなければ 422 |

承認・却下が controller の次の tick と計画の実行に届くことは `crates/celeris/tests/goal_loop_human_ops_e2e.rs` の
`goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject` が確かめる。

### controller の mode

mode は `off`（既定）→ `dry_run` → `shadow` → `enabled` の順に上げる。上げるのは人の token だけ、`off` に下げるのは誰でもできる。
API は `PUT /api/v1/projects/{id}/controller` `{"mode":"…","expected_revision":<rev>,"reason":"…"}`（`<rev>` は `GET` の `state.revision`。違えば 409）。
画面は「自動運営」の「自動運営の切り替え」（「観察だけにする」= `shadow`、「有効にする」= `enabled`、「止める（従来の CoS に戻す）」= `off`。
`dry_run` は API だけ）。領域 `project_controller` の上げ方は上の「人の手順」の「判定の領域を上げる」。

| mode | 前提 | 人の手順 | 確認 | 本番 |
|---|---|---|---|---|
| `dry_run` | `[project_controller] enabled = true`、領域 `compare` 以上 | `curl -sS -X PUT -H "$H" -H 'Content-Type: application/json' -d '{"mode":"dry_run","expected_revision":<rev>,"reason":"…"}' "$A/api/v1/projects/$P/controller"` | `curl -sS -H "$H" "$A/api/v1/projects/$P/controller/decisions" \| jq '.items[] \| {id, mode, effect_state}'` の `effect_state` が `suppressed`。起票・CoS run 0 | 可（「4a」の段 1） |
| `shadow` | `dry_run` と同じに加え、`allowed_project_ids` に案件がある | 同じ API で `"mode":"shadow"`、または画面の「観察だけにする」。本番では `pc_rollout.py preflight --stage shadow` が `go` のときだけ（「4a」の段 2） | 判断が `suppressed` のまま・CoS run 0。24 時間の監視の報告の `violations` が空 | 可（本番の上限） |
| `enabled` | 領域 `ts`（または `canary` で選ばれた案件）。起票の許可（`launch_root`）は同じ操作で 1 件できる（上の「許可の範囲」） | 同じ API で `"mode":"enabled"`、または画面の「有効にする」 | root が label `project-controller` で起票される。`GET …/authority` の `grants` に `launch_root` | 非本番だけ。本番は人の新しい決定が要る |

### rollback

上から順に行い、効いた所で止める。詳細と確認の項目は上の「5. rollback」と「2. schema migration の戻し方」。判断・wake・Roadmap・許可の行は消さない
（`--restore-db` を使ったときだけ、写しの後に書かれた行が失われる）。

| 順 | 誰が | 何を | 確認 |
|---|---|---|---|
| 1. mode を戻す | 誰でも（人・operator・CoS） | 画面の「止める（従来の CoS に戻す）」、または `curl -sS -X PUT -H "$H" -H 'Content-Type: application/json' -d '{"mode":"off","expected_revision":<rev>,"reason":"…"}' "$A/api/v1/projects/$P/controller"`（本番の shadow なら `python3 -I scripts/dev/pc-rollout/pc_rollout.py undo --api $A --token-file $T --project $P --reason "…" --domain-to compare`）。領域も戻すときは `celerisctl script mode project_controller compare`（または `rust`） | `state.mode` が `off`。以後 `…/controller/decisions` の件数が増えない。作成済みの root は残る（中止は別の操作） |
| 2. config の欄を消して再起動 | 人 | 足した `[project_controller]`（下の節を含む）と `[review] goal_grader_script` を消す（または上の手順 2 の写しに戻す）。`systemctl --user restart celeris@<sha12>` | 上の「5. rollback」の順 3 の確認。daemon が起き、journal に設定エラーが無い |
| 3. release を戻す | 人 | 2 を済ませてから `scripts/selfdeploy/rollback.sh`。schema が進んでいれば `--restore-db`（「2. schema migration の戻し方」） | `celerisctl` の schema version と稼働版 |

### 画面での辿り方

9 項目は全て `/projects/<案件 id>` から辿れる。Chat は頁の上の CoS の link で案件の CoS thread を開く。
節の名前は `/projects/:id` の見出し。詳しい手順・API・試験は `agent-docs/progress/2026-12-07-goal-loop-ui-path.md` の表。
9 項目を画面の操作で順に辿る試験は `web/e2e/work/goal-path.spec.ts`（段 (1)〜(9)）。

| # | 項目 | 開く画面 |
|---|---|---|
| 1 | 目標と達成条件 | 「自動運営」の「長期方針」（依頼文の正本は折りたたみ）→「途中目標の到達」→「Roadmap」（承認済みの版と未承認の提案の Outcome・acceptance） |
| 2 | 現在の戦略と根拠 | 「案件の概要（14 項目）」の「承認戦略」「候補の比較」→ 行の link「成果物 strategy/<id>/v<n>.json」（`/tasks/:id?tab=artifacts`）。Chat の案件 thread の案（採用は承認ではない） |
| 3 | 実測の進捗 | 「途中目標の到達」（Outcome の行の goal-grader の判定の link）→ 概要の「検証の状況」「最新に得た知見」→「途中目標と仕事」「計画の DAG」 |
| 4 | 反証された仮説 | 概要の「仮説」「反証」「検証の状況」と、概要の先頭の強い警告 |
| 5 | 次の行動・実験 | 「自動運営」の「今後の作業」→ 概要の「次の検証」「現在の実験と Task」→「計画の DAG」 |
| 6 | blocked の理由と再開条件 | 「自動運営」の phase の badge →「待機と人の要件」（待機の理由と「再開の条件」）→ `/notifications` の通知 |
| 7 | 承認の要求 | `/inbox?project=<案件 id>`（案件の画面の「判断待ち N 件」の link）、Chat のカード、「自動運営」の「許可」と「Roadmap」の提案 |
| 8 | 費用と予算 | 概要の「予算と spent」→「自動運営」の「今後の作業」の今日の使用量 / 上限と guard の上限 →「待機と人の要件」の許可の残り回数と期限 |
| 9 | 成果物へのリンク | 「成果物」節（root ごとの一覧と viewer）→ 概要の各項目の link →`/tasks/:id?tab=artifacts` |

人の 4 操作（Roadmap の修正、戦略の承認・却下、決定の回答、待ちの解除）が controller の tick と計画の実行に反映されることは
`crates/celeris/tests/goal_loop_human_ops_e2e.rs` の 4 本（`goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject`・
`goal_loop_human_ops_e2e_strategy_approve_and_reject`・`goal_loop_human_ops_e2e_decision_answer_releases_only_waiting_unit`・
`goal_loop_human_ops_e2e_wait_release_survives_restart`）が確かめる。
