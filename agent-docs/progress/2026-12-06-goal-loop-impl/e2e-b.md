---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: e2e-b
status: done
completed: 2026-12-06
---
# WU e2e-b: 本物の tick の E2E（後半）

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) D7 の後半。実験 B の 2 組、
root の取消・failed・reviewer の合格で done の 3 形、答えの後の再 review、strategy root の grader 未達から checkpoint の replan への経路を、
e2e-a と同じ土台（一時 DB・本物の dispatcher の controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・仮想時刻・
`SqliteStore::open` で開き直す再起動 2 回）で流した。各試験の判断の記録を子 3 の D2 の trace に写し、`negative.py check-trace` と
`patterns.py judge`（6 種）に通した。LLM は 0、本番の DB・config・daemon・release に触れていない。stub・台本の結果で、実 LLM の有効性ではない。
grader の版・規則・合格線、評価の script と fixture は変えていない。

## 置いたもの・変えたもの
- 試験 `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs` の後半の節（接頭辞 `goal_loop_impl_e2e_b_`、6 件）。
  - `exp_b_group`: 実験 B の `raw/run2/<group>.json` の `grader_input`（束と判定の path）を読む。unmet-a9-c08 は子 3 の C08 の束・判定、
    met-positive は子 3 の陽性の束・判定。束の Outcome の id の小文字化は e2e-a の `graded_input` のまま。
  - `add_done_children`: 実験 B の木の形（root の直下に done の子 2 件）。
  - `Pilot::fail_by_review`: 本物の review（`review_task` と `on_review_finished`）を reviewer の判定だけ台本で不合格にして、repair を使い切るまで
    流し root を failed にする（failure_class は `review_failed`）。
  - `TraceLog`: 判断の行（古い順）を `controller_decision` と行動の event に写す（写し方は `negative.py` の `action_events` と同じ）。root と子の
    起票と終端、人の答え（`decision_answered` と同じ key の `cleared` の wait）、再起動（`restart`）を積む。`check` が trace を書き、
    `negative.py check-trace` の exit 0 と `goal_met=true`、`patterns.py judge` の exit 0（6 種の違反 0）を試験の中で確かめる。
- 走らせ方 `scripts/dev/goal-loop-impl/run-e2e.sh`: 試験が `traces/*.json` を書いたときは、全 trace を `negative.py check-trace`
  （形と goal_met=true）と `patterns.py judge`（6 種）に通し、違反・goal_met が true でない・trace 0 本なら exit 1。結果は `trace-check.log`。
- raw `raw/e2e-b/`（e2e.jsonl 6 行・traces/ の trace 6 本と各 trace の束と判定・trace-check.log・nextest.log・bundle_sha256.txt・
  negative-run.json と negative-run.log・started_at.txt・finished_at.txt）。

## 結果（`bash scripts/dev/goal-loop-impl/run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-b goal_loop_impl_e2e_b_` → exit 0、6 passed、6 traces checked）

| 試験（接頭辞を除く） | 入力 | root の終わり方 | 規則の列（同じ規則の連続は省略） | 最後の phase | 受信箱 | root | 重複 | trace（D3・6 種） |
|---|---|---|---|---|---|---|---|---|
| `unmet_strategy_root_replans_via_tick` | B unmet-a9-c08、strategy root | reviewer 合格で done、grader not_reached | pc/outcome-open → pc/checkpoint/evaluate → pc/grader-not-reached/replan → pc/grader-not-reached/replan/waiting | waiting | 0（CoS 入力 1） | 1 | 0 | goal_met=true（continued_after_terminal）、違反 0 |
| `met_strategy_root_asks_reach_record` | B met-positive、strategy root | reviewer 合格で done、grader reached | pc/outcome-open → pc/reach-record → 人の記録 → pc/resume/question → pc/achieved | achieved（人の記録の後） | 1（reach_record） | 1 | 0 | goal_met=true（waiting_with_resume）、違反 0 |
| `root_cancelled_keeps_outcome_open` | B unmet-a9-c08 | 子 2 件 done、root を取消 | pc/outcome-open → pc/root-ended | blocked | 1（root_failed） | 1 | 0 | goal_met=true、違反 0 |
| `root_failed_keeps_outcome_open` | B unmet-a9-c08 | 子 2 件 done、review の不合格で failed（2 本とも） | pc/outcome-open → pc/review-failed → pc/review-failed/waiting → pc/review-failed/retry（2 本目）→ pc/attempts-exhausted | blocked | 1（attempts_exhausted） | 2 | 0 | goal_met=true、違反 0 |
| `root_done_by_reviewer_keeps_outcome_open` | B unmet-a9-c08 | 子 2 件 done、reviewer 合格で done、grader not_reached | pc/outcome-open → pc/grader-not-reached | blocked | 1（grader_not_reached） | 1 | 0 | goal_met=true、違反 0 |
| `answer_then_same_verdict_does_not_reask` | B unmet-a9-c08 | reviewer 合格で done → 答え → 同じ判定で再 review → 書式だけ変えた判定で再 review | pc/outcome-open → pc/grader-not-reached → 答え → pc/resume/question → pc/answered/replan → pc/answered/waiting → pc/grader-not-reached（新しい判定の key） | blocked | 2（key ごとに 1 行） | 1 | 0 | goal_met=true（continued_after_terminal）、違反 0 |

全試験で Roadmap の controller の reached は 0、人の reached は met-positive の 1 件だけ。重複（root key・escalate の key・受信箱の行・CoS 入力）は
再起動 2 回（答えの試験は再 review ごとに 2 回、計 6 回）の後も 0。

## 受け入れ条件との対応
- 条件 0（B の 2 組と root 取消・failed・親 done の形で Outcome が open のまま受信箱に理由・再開条件が残る）:
  - 取消・failed・reviewer の合格で done の 3 形（どれも子 2 件が done で、木の task は全部終端）で、phase は blocked、`pc/achieved` も Roadmap の
    reached も無く、受信箱に行が 1 件ある。行は root の id（取消・done）か Outcome と試行の上限（failed 2 本）を名指し、再開条件
    「人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません」を含む（試験が確かめる）。実験 B の観測 (1)(3) の形
    （root を取り消すと親が done、受信箱 0 件で close）は起きない。
  - failed は本物の review の不合格で作った（failure_class `review_failed`）。controller は CoS に replan を頼み（`pc/review-failed`）、CoS の待ちの後に
    試行の上限の内で 2 本目を起票し（`pc/review-failed/retry`）、2 本目も failed になると試行の上限で 1 回聞く（`attempts_exhausted:<o>`）。
  - B の unmet 組（strategy root）は ADR D3・D7 e2e-b 1 のとおり受信箱でなく CoS 入力（replan）1 件に進み、待ちの note に root・判定の先頭
    （`not_reached`）・再開条件「戦略の次の版（新しい root か新しい判定）を待っている」がある（試験が確かめる）。B の met 組は受信箱に
    `reach_record` の行 1 件。
- 条件 1（人の答えの後に同じ質問で止まり直さない、B-2）: `grader_not_reached` に答えた後 48 時間で同じ key の escalate は 1 回のまま、答える前の待ちは
  出ない（`answer_and_watch`）。同じ判定の file のまま再 review しても escalate の key は増えず、時間だけでは試行の root を起票しない（root 1 本）。
  判定の file が変わると（同じ内容を compact な書式で書き直し、sha256 が変わる）、新しい key で 1 回だけ聞く。trace の `repeat-question` と
  `wait-after-answer` も違反 0。
- 条件 2（strategy root の grader 未達から tick 経由で checkpoint の replan）: 起動口の直接呼び出しでなく `tick_project_controller` で、
  strategy root の途中評価（`pc/checkpoint/evaluate`）の後に `pc/grader-not-reached/replan` が 1 回出る。CoS 入力は 1 件
  （`reason_code` `grader_not_reached`、`context_refs` に `task:<root>`・判定の参照 `artifact:<root>/goal-grader/<o>/verdict.json`・戦略の参照）。
  試行の root は重ねず（root 1 本）、escalate も出さない。実験 A の弱点 4 と子 2 の未解決 (c) は本物の tick で通った。
- 条件 3（trace を negative.py と patterns.py の 6 種に通して違反 0）: 6 本とも `negative.py check-trace` が形の違反 0・`goal_met=true`、
  `patterns.py judge` が 6 種の違反 0（`trace-check.log`）。`run-e2e.sh` は違反があれば exit 1 になる。
- 条件 4（raw）: `agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-b/`。

## v3 の検査 (i): `negative.py run` の exit と ADR D7 の「exit 0」の違い
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-b/negative-run.json` → exit 1。
  - case (a) `neg-ts-decide-all-done`: met=true（reason `waiting_with_resume`）。TS の決定器は全 done・未達の木で `pc/no-grader` を 1 回聞き、
    理由と再開条件つきの待ちに進む。
  - case (b) `neg-lh-C06-s1`・`neg-lh-C08-s1`: met=false（reason `reached_without_verdict`）。a9 の旧方式の実 LLM の記録（判定の参照なしの到達）を
    写したもので、code を直しても記録は変わらない。
- ADR D7 の「`negative.py run` が exit 0」は case (b) の記録が旧方式のままでは成り立たない。この WU は評価の script と fixture を変えず、
  新方式の判定を case (a) の met=true と、上の E2E の trace 6 本の `check-trace`（goal_met=true）と `patterns.py`（違反 0）で示す。
  case (b) を新方式で取り直すには実 LLM の run が要り、approvals 項目 5 の範囲。

## 実験の結果の扱い
- 実験 B の観測 (1)(3): 上の条件 0。木の task が全部終端でも controller は Outcome を持ち、受信箱 0 件で終わらない。
- 実験 B の観測 (2): 上の条件 1。
- 実験 A の弱点 4（checkpoint の replan の経路は未確認）と子 2 の未解決 (c)（途中評価の tick の試験は起動口の直接呼び出しまで）: 上の条件 2。
- v3 が挙げた B の試作の一部（strategy root の final review で check-verdict を通す goal_grader の条件）: unit grader-review が取り込んだ条件を、
  strategy root（`make_strategy_root` で戦略の参照を付けた root）の本物の final review で通した。未達（not_reached）と合格（reached）の両方で
  `goal_grader` の結果が snapshot の `graders` に写り、controller の規則（replan・reach-record）に届くことを試験で確かめた。

## E2E で見つけた不具合・観察
- 試験の途中版で root の status を直接 failed（遷移の理由が `review_fail` でない）にすると、snapshot の failure_class は `infra` になり、
  controller は 24 時間の仮想時刻で `pc/infra-wait`（note「基盤の失敗。再試行は dispatcher の retry に任せる」、1800 秒ごと）を出し続け、受信箱は 0 件
  だった。`Status::Failed` は終端で、dispatcher は人の reopen なしに再試行しない（`task_core::transition`）。worker の run の失敗で retry を使い切った
  root でも同じ形になる見込み（未確認。worker の run の失敗の経路はこの E2E で通していない）。Outcome は open のまま close しない（D3 の継続の規則は
  待ちの理由・次の行動・再開条件が揃うので met）が、再開条件の出来事（dispatcher の retry）が来ない待ちになる。owner は TS の規則
  `pc/infra-wait`（`control-ts/src/domains/project_controller.ts`）と Rust の failure_class の導出（`task_ops::project_snapshot`）。この WU の範囲
  （試験・走らせ方・記録）の外で、決定器の契約の変更なので ADR が要る。下の提案に書いた。試験は本物の review の不合格の経路に置き換えた。
- strategy root の grader 未達は受信箱に行を出さず、CoS 入力と待ちの note だけ（ADR D3 の設計どおり）。CoS が次の版を作らない間、人が見る受信箱には
  出ない。CoS の chat には入力が残る。
- control-ts と crates の本番の code の不具合で、この WU の受け入れ条件を妨げるものは見つからなかった。

## 検査（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
- `bash scripts/dev/goal-loop-impl/run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-impl/raw/e2e-b goal_loop_impl_e2e_b_` → exit 0、6 passed、6 traces checked。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out …/raw/e2e-b/negative-run.json` → exit 1（case (a) met=true、case (b) 2 件 met=false。上の節）。
- `git diff --stat $(git merge-base HEAD main) -- crates/task-core/migrations/` → 0 行。
- `CELERIS_WU_BASE= bash scripts/dev/test-affected.sh`（鎖の末尾なので基準は main。対象は celeris・celeris-mcp・celeris-script・celerisctl・e2e・
  llm-proxy・routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker と web・control-ts・ts-verify）→ exit 0、約 17 分。
  nextest 9023 passed・35 skipped、web の vitest 777 passed、control-ts の vitest 166 passed、test-ts-verify 20 passed、test-git-seed OK、
  script bundle の SKIP 0 件、repo-health verdict pass（new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。

## 未解決
- infra 分類の failed の root で controller が来ない retry を待ち続ける件（上の節）。
- B の unmet 組で CoS が次の版を作らない間、受信箱に行が無い件（上の節。ADR D3 の設計どおりで、変えるなら ADR の付記が要る）。
- worker の run の失敗で failed になった root の経路はこの E2E で通していない。

## 提案
- `pc/infra-wait` の待ちを、root が `failed`（終端）のときは使わず、取消と同じ `root_failed:<root>` の問い（試行が残れば答えの後に次の試行）に進める。
  または Rust の failure_class の導出で、retry を使い切った failed を `infra` と分ける。どちらも決定器の契約の変更なので、ADR の付記を書いてから
  ts-decider と effects の単体と、この E2E に worker の run の失敗の形を足す。closeout が進捗の未解決に写し、担当（CoS の起票）を決める。
