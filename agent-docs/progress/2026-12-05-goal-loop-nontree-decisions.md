---
title: goal-loop 子 4 — 木の節点でない task の worker の決定を記録する（strategy-approve が人に届かない不具合の修復）
tasks: [01M92GVGVFVPG1SH43Y73MEJ1Q]
status: done
updated: 2026-12-05
---
# goal-loop 子 4 — 木の節点でない task の worker の決定を記録する（strategy-approve が人に届かない不具合の修復）

完了日: 2026-12-05

結論: 木の節点でない atomic な task（`task.tree` が無く、有効な計画も無い `Execute` の対話でない task）の worker が
`result.json` に書いた `decisions` を、木の節点の atomic の run と同じ規則で記録するようにした。直す前は再現の 2 試験が落ち
（決定の表 0 行、task は 1 run で done）、直した後は通る。production の Rust は純増 10 行、試験は純増 1,259 行。
新しい状態・型・レイヤーは足していない。子 2 の範囲・子 1 の認可と決定・本番の config・release・controller の mode には触れていない。

WU ごとの詳細は同じ名前の dir の `adr.md`・`fix.md`・`guards.md`・`scope.md`。

## 変更（commit の件名）

- 段 design
  - `adr: 木の節点でない task の worker の決定の範囲を ADR-0079 と 11-21 の 2 つの ADR に付記し、本番の値と過去の件数を進捗に書く`
  - `progress: WU adr の進捗の commit の件名と検査の結果を直す`
  - `integrate wu/adr (phase design)`
- 段 fix
  - `fix: 木の節点でない atomic な task の worker の決定を記録する（accepts_worker_decisions に判定を 1 つにまとめ、失敗する試験で再現してから直す）`
  - `fix: is_tree_node を tree_units.rs の private な関数に戻し、WU の範囲の外（task-ops・task-worker の protocol・prompt・schema）の変更を取り消す`
  - `progress: WU fix の再試行（範囲の check の不合格の原因と直し方）を書く`
  - `progress: WU fix の提出時の HEAD の検査の結果と LoC の差分を書く`
  - `guards: 非木の atomic な task で key の重複・上限の束ね・拒否の配送・クラスタ job の待ち・承認の照合を確かめる 8 試験を足す`
  - `scope: 決定を受け付ける run の範囲の境界（対話・v1 の WU・planner・Plan/Review/Approval の task・非木の atomic・木の節点）を試験で固める`
  - `progress: WU guards の提出時の HEAD の検査の結果を書く`
  - `guards: cluster_job_wait.rs の assert の名を持つ helper 2 個の可視性の変更を戻し、nontree_decisions.rs に非木の task の helper を置く`
  - `progress: WU guards の再試行（plan の check の不合格の原因と直し方）と提出時の HEAD の検査の結果を書く`
  - `integrate wu/guards (phase fix)`
  - `integrate wu/scope (phase fix)`
- 段 close
  - `progress: goal-loop 子 4 の task の進捗に受け入れ条件ごとの証拠と LoC の差分を書き、status を done にする`（このファイル）

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）

段 fix の統合の後の HEAD（件名「integrate wu/scope (phase fix)」の commit。この後の commit はこのファイルだけ）で実行した。
WU closeout の `$CELERIS_WU_BASE` はこの HEAD と同じ tree で、`test-affected.sh` の対象が空になる。そのため
`CELERIS_WU_BASE` を外し、task 全体の変更（基準 `git merge-base HEAD main`）で走らせた。

- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（896 秒）。
  - 対象 crate: celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker（`--list` で確認）。
    web の型検査と unit 試験は対象に入らなかった（web/・docs/api/ と task-api 本体を変えていない）。
  - repo-health: verdict=pass、new=0・worsened=0（`size.responsibility-growth`・`deps.cycle` を含む全規則 pass）、
    `repo_health_gate: all checks passed`。
  - nextest: 6433 tests run: 6433 passed（9 slow）、32 skipped、0 failed。doc test: 失敗 0。`script bundle SKIP: 0 件`。
  - 後片付けの `rm: cannot remove …/own-eval: Permission denied` が 3 行出たが、exit code には影響しない。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0（出力 0 行）。
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (488 files)`）。
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。

提出前の再実行（このファイルを足した後。code は上と同じ）:

- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `sh scripts/dev/check-doc-links.sh` → exit 0。
- `env -u CELERIS_WU_BASE bash scripts/dev/check-health.sh` → exit 0。repo-health verdict=pass、new=0・worsened=0
  （`human-text`・`progress.index`・`doc.links` pass）、`repo_health_gate: all checks passed`。

## 受け入れ条件ごとの証拠

### 0. 直す前の失敗と直した後（`fix.md`）

- 試験: `crates/task-dispatch/src/dispatcher/tests/nontree_decisions.rs` の `nontree_atomic_decisions_recorded_without_parent`・
  `nontree_atomic_decisions_recorded_with_parent`（親は木でない `blocked` の別 task）。worker は最初の run で
  `decisions: [{key: "strategy-approve-v1", needed_before: ["self"], …}]` を書いて終える。
- 直す前（試験だけを足し、code は WU の基準のまま）: `cargo nextest run -p task-dispatch nontree_decisions` → exit 100、
  2 tests run: 0 passed, 2 failed。両方とも `decision rows (task status Done, runs 1)`、left `[]`（決定の表 0 行のまま、task は待たずに
  1 run で done）。
- 直した後: 同じ command → exit 0、2 passed。上の test-affected でも通った。

### 1. `self` の決定が表と受信箱に出て、答えまで待ち、答えが次の run に入る（`fix.md`・`guards.md`）

- 上の 2 試験（daemon の経路。偽のアダプタ、実 LLM なし）の主張:
  - 決定の表に 1 行（task・key `strategy-approve-v1`・open・`needed_before = [self]`・origin worker・run id）、受信箱
    （`task_ops::decision::open_rows`）に 1 件。最初の run の文脈は `decision_requests = true`。
  - 未回答の間は task が `ready` のまま（review・done に進まない）、10 tick 回しても run は 1 本。
  - `task_ops::decision::answer(…, "human:test", …)` の後に 2 本目の run が起き、`Event::Answered`（問いの接頭辞
    「人の決定（ADR-0079 D7）: 」と key）があり、2 本目の run の前置きの `answers` に同じ問いが入り、task は done。replay も一致。
- 子 2 の承認の照合との整合（`guards.md` の (e)）: `nontree_recorded_strategy_approval_matches_only_a_human_answer`。
  `approval_question("goal-loop", 1, sha)` の形の `strategy-approve-v1` を非木の run が書き、記録された行を task と key で選んで
  `DecisionRecord::from_row` を `envelope::human_approved(…, "sha256:<sha>")` に渡す。未回答は false、`human:test` の `approve` は true、
  `cos:chief`・`operator:test` の `approve` は false。task・key・by が揃って読める。子 2 の照合の変更はこの task の基準の main に
  入っていないので、今の `human_approved` で確かめた。

### 2. 既存の制限・経路と木の節点の挙動（`guards.md`・`scope.md`・ADR）

- 同じ key の再提出: `nontree_resubmitted_same_key_and_question_adds_no_row` → 行は 1 件（answered）のまま、`rejected` も未回答も出ない。
- 未回答の上限: `nontree_decisions_over_the_open_limit_are_bundled` → 10 件の `self` の決定が個別 7 件＋束ね 1 件の 8 行。
- 書式の誤りで拒否した決定を人に届ける経路（ADR 2026-11-18）: `nontree_non_array_decisions_hold_the_task`・
  `nontree_unit_needed_before_holds_the_task`・`nontree_stage_needed_before_holds_the_task` → `rejected` 1 件が受信箱に出て、
  task は答えまで止まる。
- クラスタ job の待ちの決定（ADR 2026-11-21-cluster-job-wait-worker-decisions）: `nontree_cluster_wait_decisions_job_end_first`・
  `nontree_cluster_wait_decisions_answer_first` → job の終了と答えの両方が揃うまで run を起こさない。
- 木の節点の task の既存の挙動: `tree_decisions.rs`（20 試験）と `cluster_job_wait.rs`（22 試験）は主張を変えずに通る
  （`tree_decisions.rs` は doc comment だけ変更、`cluster_job_wait.rs` は道具の可視性だけ変更で `assert` を含む行の差分 0）。
- 範囲の境界（`scope.md`）: s1〜s5 の 5 試験が、対話・v1 の WU・planner・`Plan` の task の run では読まず前置きの節も出さないこと、
  非木の atomic・v3 の leaf・木の子 task の run では節が出ることを確かめる。
- 突然変異の確認: 非木の枝を外すと `nontree_decisions` の 10 試験すべてが落ちる（`guards.md`）。範囲の条件を外すと scope の 5 試験
  すべてが落ちる（`scope.md`）。
- `limits.enabled = false` の扱い: 木の節点でない task の決定も記録しない（前置きの節も出さない）。理由は、止め
  （`decision_self_hold`）・前置きの書き方の節・答えの注入が同じ flag で切り替わり、記録だけを flag の外に出すと、記録されても task を
  止めない決定ができるため。試験 `tree_disabled_ignores_worker_decisions` は残して通る。ADR-0079 の付記（2026-12-05）の 4. に書いた。

### 3. ADR の付記・過去の件数・新しい状態なし・LoC（`adr.md`）

- ADR の付記の節の名前:
  - `agent-docs/adr/0079-recursive-task-decomposition.md`: 「## 付記（2026-12-05）: 木の節点でない task の worker の決定」
    （「### 契機」「### 決定」。決定の 1.〜6. は受け付ける run・受け付けない run と理由・規則・`enabled = false` の扱い・代償・
    置き換える記述）。R3a 付記 11. に「（範囲は付記（2026-12-05）で広げた）」の注記。
  - `agent-docs/adr/2026-11-21-worker-decisions-fail-closed.md`: 「## 付記（2026-12-05）: 決定を受け付ける run の範囲」。
  - `agent-docs/adr/2026-11-21-cluster-job-wait-worker-decisions.md`: 「## 付記（2026-12-05）: 決定を受け付ける run の範囲」。
- 代償（ADR-0079 の付記 5.）: 今まで捨てられていた atomic な task の決定が受信箱に届き、件が増えうる。`self` の決定を書いた task は
  答えまで review・done に進まない。D7 の形でない `decisions` も拒否のまとめ 1 件になり、task は答えまで止まる。
- 本番 config の値: `~/.config/celeris/config.toml`（mtime 2026-11-26 03:10Z。2026-12-05 に読み取りだけで確認）の
  `[execution.tree]` は `enabled = true`。走っている daemon が読み込んだ値は未確認。
- 過去の件数の見積もり（読み取り専用。本番の DB・config・KB に書き込んでいない）:
  - 新しい範囲の task の `result.json` に D7 の形の決定があったと確かめたのは 1 task（子 1 01M9297Q66MS329DFNS1R0QBN4、
    `strategy-approve-v1`）。
  - D7 の形でない `decisions`（key の無い `{"what", "why"}` の形）を書いた run が 6 task・6 run（2026-11-09〜11-26）。修復の後は拒否の
    まとめになり task を止める。
  - script で D7 の形の決定を書いたかもしれない候補が 3 task（未確認）。
  - 約 4 週間で最大 10 task、週に 2〜3 件の受信箱の件が増えうる。`result.json` は run の始めに消えるので、task ごとに最後の run の分しか
    数えられない。
- 新しい状態・型・レイヤー: 足していない。production の差分は `Dispatcher::accepts_worker_decisions`（`pub(super)` の method 1 個）を
  足し、`Dispatcher::is_tree_node`（method）を同じ file の private な関数にしただけ。struct・enum・event の種類・設定の欄・DB の列・
  migration・決定の kind の追加は無い（`git diff` の production の行で確認）。`Dispatcher` の method の数は基準と同じ 374
  （repo-health `size.responsibility-growth` pass）。
- LoC は下の「LoC の差分」。

### 4. 範囲を守ったこと

- 子 2 01M9297Q6DFJ8AMHNJ404ZJTH4 の範囲: 変えていない。`git diff --name-only $(git merge-base HEAD main) HEAD` に
  envelope・project controller・R1・cron tick・`prompt_ancestors`・`worker_finish.rs`・task-core・control-ts・config の path は無い。
  変えた code の path は `crates/task-dispatch/src/dispatcher/`（`tree_units.rs`・`dispatch_run.rs`・`dispatcher.rs`・`run_context.rs`
  と試験）と `crates/task-worker/src/preamble.rs`（doc comment）だけ。
- 子 1 の認可の件と決定: 答えていない。子 1 を reopen していない。worker の run は DB を読み取りだけで開き、決定・認可の API を呼んでいない。
  本番 DB を読み取り専用で引いた結果（2026-12-05 提出前）: 子 1 の status は `blocked`、受信箱の件
  `authorization-01M92C5FFG4XNXS1H0HVV4EWGG` の state は `escalated`（未回答）、`decisions` 表に key が `strategy-approve%` の行は 0 件。
- 本番の config・release・controller の mode: 変えていない。config.toml の mtime は 2026-11-26 のまま。release の作成・昇格、
  daemon の再起動、controller の mode の変更はしていない。LLM の評価 run を起動していない。承認ゲートと安全の境界は弱めていない
  （新しい範囲の決定も `human:` の答えまで task を止める）。

## 決定を受け付ける run の範囲

判定は `Dispatcher::accepts_worker_decisions`（`crates/task-dispatch/src/dispatcher/tree_units.rs`）の 1 か所。`result.json` を読む側
（`worker_decisions`）と前置きの書き方の節（`RunContext.decision_requests`）は同じ判定を使う。どれも `[execution.tree] enabled = true`
のときだけ。

- 受け付ける run:
  - (i) 木の節点（`task.tree` がある task、または有効な v3 の計画を持つ task）の worker の run。従来のまま。
  - (ii) 木の節点でない task のうち、有効な計画が無く、`TaskKind::Execute` で、対話でない task の worker の run（今回足した範囲。
    CoS が親の子として直接起票した atomic な task、parent の無い atomic な task を含む）。D7 の atomic の run と同じ規則で、
    `needed_before` は `self` だけ。
- 受け付けない run:
  - 対話の task の run（返事が成果。人への問いは返事で返す）。
  - `Plan`・`Review`・`Approval` の task の run（`Review`・`Approval` はそもそも worker の run を起こさない）。
  - v1/v2 の計画の WU の run と、有効な v1/v2 の計画を持つ task の run（止めと解放が v3 の WU の行にしか無い）。
  - planner の run（計画の `decisions` が正本の経路）。
  - `[execution.tree] enabled = false` のときの全ての run。

## LoC の差分（基準は `git merge-base HEAD main`）

数え方: `git diff --numstat $(git merge-base HEAD main) HEAD` の行を、`.rs` のうち `tests/` の下・`*_tests.rs`・`tests.rs` 以外を
production、それらを試験に分けて足した（追加・削除の行数。空行・コメントを含む）。

| 区分 | 追加 | 削除 | 純増 | file |
|---|---|---|---|---|
| production（Rust） | 38 | 28 | +10 | `tree_units.rs` +29/−20、`dispatch_run.rs` +4/−4、`dispatcher.rs` +2/−2、`run_context.rs` +1/−1、`preamble.rs` +2/−1 |
| 試験（Rust） | 1,268 | 9 | +1,259 | `nontree_decisions.rs` +770（新規）、`nontree_decision_scope.rs` +476（新規）、`cluster_job_wait.rs` +10/−7、`tests/mod.rs` +8、`tree_decisions.rs` +4/−2 |
| ADR | 77 | 1 | +76 | ADR-0079 +55/−1、11-21 の 2 件 +12・+10 |
| 進捗 | 471 | 0 | +471 | WU の 4 file（このファイルは含まない） |

- production が増えた理由: 判定の関数 `accepts_worker_decisions`（本体 5 行）とその doc、`worker_decisions` などの doc・コメントの範囲の
  説明。前置きの判定の写し（`dispatch_run.rs`）は消して同じ関数を呼ぶようにし、`is_tree_node` は method から 3 行の private な関数にした。
  repo-health の数え方で dispatcher module の本体の行は基準以下。
- 試験が増えた理由: daemon の経路（偽のアダプタ・一時ディレクトリ・偽の job の通知・本物の prompt）で、再現の 2 試験、既存の制限と経路の
  8 試験（key の重複・上限の束ね・拒否 3 種・job の待ち 2 種・承認の照合）、範囲の境界の 5 試験を 1 本ずつ通すため。

## 本番への移行

- config の書き換えは無い（設定の欄を足していない・消していない。本番の `[execution.tree] enabled = true` のままで修復が効く）。
- DB の migration は無い。
- release の作成と昇格は人と外部の運用者の手順（`scripts/selfdeploy/release.sh` の release gate → 運用者の昇格）。この task では
  行っていない。
- 昇格の後の流れ（この task の範囲外）: 運用者が修復の本番入りを確かめて子 1 の認可に once で答える → 子 1 の次の run が
  `strategy-approve-v1` を出し直す → 人が答える。
- 昇格の後、受信箱に新しい範囲の task の決定と拒否のまとめ（D7 の形でない `decisions`）が出始める。見積もりは週に 2〜3 件。

## 未解決

- 旧い範囲（木の節点の run だけ）を書いた doc・コメントが、どの WU の範囲にも入らず 4 か所残る（挙動には影響しない）:
  `crates/task-worker/src/protocol.rs:664` の `RunContext.decision_requests` の doc、その写しの
  `docs/protocol/worker-protocol.schema.json:4980` の description（`UPDATE_SCHEMA=1` で作り直す。試験 `committed_schema_matches_generated`
  が一致を見る）、`crates/task-worker/src/claude_code/prompt.rs:222` のコメント、`crates/task-dispatch/src/dispatcher/worker_finish.rs:678`
  のコメント（「木の節点の atomic の run」。高 risk の path class `worker-finish`）。この WU はコードを変えない。
- 過去の件数の候補 3 task（01M7RFVV60RQTDKYEWAEH4YYGT、01M7X6ZVVC1ETP9AJZPRC6WD8P、01M7YWAC1JMG1Y87EA9XM1QSJ8）が自分の
  `result.json` に D7 の決定を書いたかは未確認。
- 走っている daemon が読み込んだ `[execution.tree] enabled` の値は未確認（file の値だけ読んだ）。
- `cargo clippy -p task-dispatch --tests -- -D warnings` は基準からある `crates/task-dispatch/src/dispatcher/tests/human_gates.rs:759` の
  `collapsible_if` で落ちる（この task の file ではない。repo の検査 command は `--tests` を付けない）。
- v2 の計画の WU の run は試験していない（v1 と同じ判定で範囲の外。`scope.md`）。

## 提案

- 上の 4 か所の doc・コメントを、`crates/task-worker/` と `docs/protocol/`・`worker_finish.rs` を範囲に含む小さな task で直す。文面の例は
  「`[execution.tree] enabled` で、決定を受け付ける worker の run（木の節点と、計画の無い Execute の非対話の task。dispatcher の
  `accepts_worker_decisions`）だけ `true`」。
- D7 の形でない `{"what", "why"}` の `decisions` を書く worker が 4 週間で 6 task あった。昇格の後に拒否のまとめが受信箱に出続けるなら、
  前置きの checkpoint の説明（`decisions` の欄の名前が D7 と同じ）を見直す。
