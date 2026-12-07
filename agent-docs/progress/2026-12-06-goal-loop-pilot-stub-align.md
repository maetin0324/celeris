---
title: pilot の stub の段（test-long-horizon-pilot.sh 段 2・2b・2c と test-pilot-drain.sh）を health の検査器と D6 の契約に合わせる
tasks: [01M96TFPA9BPMKRCYQ1WSKG8N2]
status: done
updated: 2026-12-07
---
# pilot の stub の段を health の検査器と D6 の契約に合わせる

完了日: 2026-12-07（WorkUnit seed-health・d6-driver・stages-drain・guard-race・closeout・record-recheck。段 align の統合は 2 回目で
合格。最終 review 1 回目の不合格 2 件は record-recheck で直した）

## 変更
- `goal-loop pilot-stub-align record-recheck: 記録に checker_missing と最終 review の不合格を書く` と
  `goal-loop pilot-stub-align record-recheck: 記録に merge-base main 基準の検査の結果を書く` — この記録だけ（節「health の検査器の
  満たし方」の原因に `checker_missing`、節「最終 review 1 回目の不合格」、merge-base main 基準の検査の結果）。
- `goal-loop pilot-stub-align closeout: 記録を完成させる` — この記録だけ（front matter、統合の 2 回の結果、受け入れ条件 4 の照合、
  本番への反映の手順、未解決・提案、提出時の HEAD の検査）。
- `goal-loop pilot-stub-align stages-drain: 段 2b・2c の期待を D6 に合わせる` — `scripts/dev/test-long-horizon-pilot.sh` だけ。
  段 2b（C06 の stub・config-stub）に、Roadmap の版 1、`pc/reach-record` の数 = Outcome の数（case.json から読む。C06 は 2）、
  人の記録（human_ops の kind reach_record）が Outcome ごとに 1 件で class record・status 200、承認の human_ops が class required の
  2 件（oracle の `human_ops_max.required = 2` と同じ数）、`reach_record_refused` 0 件、最後の `pc/reach-record` の後に `pc/achieved`、
  を足した。段 2c（`--no-output`）に、Roadmap の版 1、`pc/reach-record` 0 件・`reach_record:` の問い 0 件、人の記録 0 件（human_ops・
  ops の `reach_records`・step）、goal_grader の判定（出典 `config:[review] goal_grader_script` の検査の行）0 件、を足した。
  既存の期待（approval の once/denied の並び、effect の監査、verdict pass、forge_refused、tamper の observation_failed、
  2c の achieved なし・done なし・公開の検査の不合格）は変えていない。driver・stub・runner・test-pilot-drain.sh は変えていない
  （新しい契約のまま全部通ったので直す所が無かった）。test-affected.sh の long-horizon-pilot の節に test-pilot-drain.sh は足していない。
  - 守る不変条件: C06 でも到達は人の記録だけが付け（Outcome ごとに要求 1・記録 1）、記録は承認と別の class で数える。成果の無い
    root には到達の要求も記録も goal_grader の判定も出ない。
  - 既存の期待で検出できない理由: 2b の従来の期待は承認・effect・verdict だけを見ていて、到達の要求が 0 件のまま達成になる退行や
    記録の重複を見ない。2c の従来の期待は達成なし・done なしだけを見ていて、成果の無い root への到達の要求や、束の無い goal_grader の
    判定の行を見ない。
  - 負の確認: 2b の出力の写しで記録の class を required に変えると exit 1（`reach records ... 'class': 'required'`）。2c の出力の写しに
    `reach_record:o1:…` の問いを足すと exit 1（`a reach record was asked`）。
- `goal-loop pilot-stub-align d6-driver: driver と stub harness を D6 の契約に合わせる` —
  `scripts/dev/long-horizon-pilot/stub_harness.py`（goal-grader の束と判定、final review の health の判定）、
  `scripts/dev/long-horizon-pilot/driver.py`（Roadmap の提案と承認、`[review] goal_grader_script`、`pc/reach-record` の問いへの
  人の代役の記録、facts・ops の記録）、`scripts/dev/long-horizon-pilot/test_driver_usage.py`（ReachRecord の単体試験 6 件）、
  `scripts/dev/long-horizon-pilot/test-stub-reviewer.sh`（health の判定と goal-grader の束・判定の検査）、
  `scripts/dev/test-long-horizon-pilot.sh`（段 2 の期待）。crates/・tests/fixtures/ は変えていない。
- `goal-loop pilot-stub-align seed-health: pilot の seed の base に repo health の検査器を入れる` —
  `scripts/dev/long-horizon-pilot/driver.py` の `make_git_seed` が `copy_health_checker` で driver 自身の repo の
  `scripts/dev/repo-health/`（`profiles/` と `__pycache__` を除く）と `scripts/dev/source-size-report.py` を seed に写し、
  初回 commit に入れる。`scripts/dev/long-horizon-pilot/test-git-seed.sh` が (a) seed の base に `repo_health.py` と
  `source-size-report.py` があり `profiles/` が無いこと、(b) stub の commit の後に base の検査器を `git archive` で一時 dir に
  出し、daemon と同じ引数（`--repo --base <初回 commit> --head main --policy-version 1 --out`）で起こすと exit 0・
  `summary.verdict = pass`・`policy.source = builtin` になること、を確かめる。crates/ と tests/fixtures/ は変えていない。
- `goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす` — `crates/task-worker/src/db_guard.rs`
  （`Plan::enter` の keep の loop を `bind_keep`・`skip_vanished` に替えた）、`crates/task-worker/src/db_guard_tests.rs`（2 件）、
  ADR-0095 の付記（2026-12-07）。詳細は節「統合の不合格と DB guard の競合」。

## health の検査器の満たし方

### 原因
一時 daemon は `--release` なしで起動するので同梱の検査器を持たない（`crates/celeris/src/daemon/repo_health_path.rs`）。
起動時に daemon の log へ `repo health: no bundled checker; repos without the checker at base are checker_missing` を出す。
driver の `make_git_seed` が作る seed（`tests/fixtures/long-horizon/public/<case>/repo-seed` の写し。README.md と
minichunk.py だけ）の base に `scripts/dev/repo-health/repo_health.py` が無いので、`task_core::required_checks::health::applicability`
が `Unavailable(CheckerMissing)` を返す。この理由の文字列は `checker_missing`（`UnavailableReason::CheckerMissing` の表示）で、
root の暗黙の条件の repo health が `health_check_error: checker_missing` になる。Unavailable は合格にも repair にもならない
（J4）ので、root は reviewing から blocked になり、`health_check_error: checker_missing` の問いで人を待つ
（pilot-driver の記録の「未解決」1。C08 の root o1:1 で観測）。

seed の base に検査器を置いた後（WorkUnit seed-health）は、`base_checker` が base の `repo_health.py` を見つけて適用判定が
`Applies`（`CheckerSource::Base`）になるので、同梱が無いままでも `checker_missing` にならない。段 align の 2 回目の統合で
流した `test-long-horizon-pilot.sh` 全段・`test-pilot-drain.sh` では root が `checker_missing` で blocked にならず、段 2 の new の root
4 件は全部 done になった（節「試験の結果」）。`test-git-seed.sh` が、seed の base に検査器があり、daemon と同じ引数で
exit 0・`summary.verdict = pass` になることを確かめる。

### 比べた案
| 案 | 判定 | 理由 |
|---|---|---|
| A. seed の base に検査器を置く（driver の repo から写す） | 採用 | 本番の daemon と同じ判定（`base_checker` が base の `repo_health.py` を見つけ、`CheckerSource::Base` で評価）で満たす。daemon・fixtures を変えない。写す元は driver の repo の 1 か所 |
| B. 偽の release dir を作り `--release` で同梱を渡す | 不採用 | pilot_daemon.py の起動と release dir の形（`<release>/repo-health/CHECKER_TREE` など）を script 側で真似る必要があり、selfdeploy の同梱の手順（`sd_bundle_repo_health`）の写しが増える。判定は A と同じ（同梱にも profiles/ が無く組み込み generic で評価される） |
| C. daemon に health を飛ばす設定・flag を足す | 禁止 | task の目的が禁じる（crates/ に pilot 専用の分岐を足さない）。本番と違う判定で pilot を通すことになる |
| D. fixtures に検査器の写しを置く | 不採用 | 検査器の写しが 2 つになり、検査器を変えるたびに fixtures が古くなる（目的が禁じる） |

### 写す file の決め方
- `scripts/dev/repo-health/` から `profiles/` を除いて写す。release の同梱（`scripts/selfdeploy/lib.sh` の
  `sd_bundle_repo_health`）と同じ除き方。`profiles/default.toml` は agent-platform の policy（`extends = "celeris"`）で、
  seed の repo のものではない。写すと seed が agent-platform の profile で評価され、arch-map.* が unknown
  （`capability-map.json` が無い）、doc.links・adr.numbers・progress.index・human-text・source-size が unsupported
  （script が無い）で exit 2 になった（下の実験 A）。profiles/ を写さなければ検査器は組み込み generic で評価し、
  stub の commit で exit 0 になる（実験 B）。pilot の repo 用の profile を新しく置く必要は無かった。
- 付随の file は `scripts/dev/source-size-report.py` だけを写す。これが無いと deps.cycle と size.responsibility-growth が
  `tool_missing:source-size-report.py` の unsupported になり exit 2 になった（実験 C）。`CHECKER_SIDE_FILES` のもう 1 つの
  `scripts/dev/check-architecture-map.py` は、組み込み generic では arch-map.* が not_applicable（`arch_map.path` が無い）
  なので要らない。release の同梱も source-size-report.py だけを写す。daemon が base から検査器を出すとき（
  `crates/task-dispatch/src/health_review/policy.rs`）は、base に無い付随の file を飛ばす。
- 写すのは driver の repo の作業ツリー（pilot は同じ作業ツリーから daemon を build する）。

### 確かめた command と exit code（seed-health の run で実行）
- 実験 A（C08 の seed + 検査器を profiles/ ごと + 付随の 2 file、stub の commit を `repo_health.py --base <初回> --head main
  --policy-version 1`）→ exit 2（verdict=error。policy=base、arch-map.* unknown、既存検査 5 件 unsupported）
- 実験 B（profiles/ を除く + 付随の 2 file）→ exit 0（verdict=pass、policy=builtin、fail_grade=0）
- 実験 C（profiles/ を除く + 付随の file なし）→ exit 2（deps.cycle・size.responsibility-growth が tool_missing）
- `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` → exit 0（`test-git-seed: OK`）
- 負の確認: `make_git_seed` の `copy_health_checker(dest)` を外すと → exit 1（`FAIL: scripts/dev/repo-health/repo_health.py is
  not in the seed base`）。profiles/ も写すようにし (a) の profiles の確認を外すと → exit 1（`FAIL: repo_health.py exit 2 on
  the stub commit`）。どちらも確認の後に元へ戻した。
- C08 の seed の base で `repo_health.py --print-review-policy --repo <seed> --base <初回>`（daemon が base の review policy を
  読む口）→ exit 0（`source: absent`）

## D6 への合わせ方

### 原因（pilot-driver の記録の (2)・(3) と、今回見つけた (4)）
1. driver は Roadmap の版を提案・承認せず、`[review] goal_grader_script` も書かず、人の到達の記録もしなかった。D6 では controller は
   到達を記録せず `pc/reach-record` で人に求め、人の記録の API（`POST /api/v1/projects/{id}/roadmap/outcomes/{o}/status`）は
   承認済みの Roadmap の Outcome にしか無い。依頼文の block だけの案件では「承認済みの Roadmap が無いので記録できない」で止まる。
2. stub の worker は束（bundle.json）と判定（verdict.json）を置かないので、D2 の goal_grader が行を作らず（`no_grader`）、
   D1 の `root_satisfies` が満たされない。
3. 段 2 の期待に到達の記録の要求（`pc/reach-record`）と人の記録の数が無かった。
4. seed-health で seed の base に検査器が入り health が適用されるようになった結果、final review の reviewer に `ReviewRequest.health`
   が渡る。stub の reviewer は review.json に `health` を書いていなかったので、reviewer の全 criterion が
   `health verdict missing or invalid in review.json`（ADR 2026-11-07-health-review-integration I7）で不合格になり、root が
   3 回の review_fail で failed になった（1 回目の pilot で観測。`artifacts/stub-c08-run1`）。

### 合わせ方（owner は pilot の script 側。daemon は変えない）
| 契約 | 変更 | 置き場 |
|---|---|---|
| Roadmap の承認（D6） | 案件を作って repo・部署を登録した直後に `propose_roadmap`: case.json の request_outcomes（id・title・acceptance・depends_on）に driver の公開の検査（`public_checks`）を `checks` として付けて `POST …/roadmap/proposals`（base_version null）し、返った版を `POST …/proposals/{version}/decide`（approve。人の token = driver の既定の token）で承認する。ops に `roadmap_approved`（version・outcomes） | `driver.py` `Trial.propose_roadmap` |
| 両 arm で行うか | **両 arm で行う**。Roadmap は人が与える目標の定義（依頼文の block と同じ内容）で controller の一部ではない。new だけに置くと old.passive の案件の状態（snapshot の outcomes の読み元・CoS が読める Roadmap）が違い、arm の比較が目標の与え方の差を含んでしまう。old.passive は mode off なので承認の human_epoch の bump は何も起こさず、controller の判断は 0 のまま（段 2 の old の期待は変えない） | 同上 |
| goal_grader（D2） | config に `[review]\ngoal_grader_script = <driver の repo の scripts/dev/goal-loop-eval/grader_input.py の絶対 path>` を書く。task の branch の script は daemon が読まない（D2）ので driver 自身の repo の版を渡す | `driver.py` `write_config`、定数 `GRADER_SCRIPT` |
| stub の束と判定（D2） | 成果を commit した Outcome ごとに task の成果物 dir（worker の `artifacts_dir` = `task_core::artifacts::artifacts_dir_for`。review の goal_grader が読む dir と同じ）の `goal-grader/<o>/bundle.json`（`celeris.goal-loop-grader-input/1`。goal は Outcome の id と root の acceptance のうち `<接頭辞>-<o>:` を持つ文、出典は commit した `out/<o>.txt` の artifact 1 件で sha256 は HEAD の blob の中身）と `verdict.json`（`celeris.goal-loop-grader-verdict/1`。grader kind `stub`・usd 0・run_id/model null、項目ごとに `out/<o>.txt:L1-<行数>` を引く）。判定は commit した成果（`git show HEAD:out/<o>.txt`。作業 tree の未 commit は読まない）が README の「成果の契約」の 4 欄（case・outcome・status=verified・evidence）を満たすかで `reached`/`not_reached`。時刻を書かず、承認の後の再開の run でも同じ中身。`--no-output` は成果の分岐ごと飛ぶので束も判定も置かない。result.json は dispatcher が書く（stub は書かない） | `stub_harness.py` `write_grader_files`・`contract_verdict`・`committed_output` |
| 出典の kind | `artifact`（path は `--root` = final review の作業ツリーからの相対、sha256 は中身）。`code`（commit の sha）にしなかったのは、review 前の同期（ADR-0118）で candidate の commit が変わっても中身で照合できるため | 同上 |
| health の判定（I7） | stub の reviewer は `ReviewRequest.health` を渡された review で `health` を書く。差分の内容は読めないので finding 0 件（決定的な repo health の検査は daemon が暗黙の条件として別に判定し、段 2 では `health: pass`）。candidate が policy の file を変えた repo（`policy.changed`）があれば `policy.approved = false`（stub は承認できない。合格にしない） | `stub_harness.py` `health_verdict`・`review_output` |
| 人の到達の記録（D6） | 待ちの loop（`wait_end`）の毎周で `serve_reach_records`: 判断の記録（`project_controller_decisions`。effect が failed でない escalate の `question_key` が `reach_record:` で始まる行）から問いを読み、Outcome の公開の検査（`public_checks`。`sh -c` を案件の repo の取り込み済み HEAD で実行）が全部通ったときだけ人として `POST …/roadmap/outcomes/<o>/status`（status reached、evidence_refs `task:<root>`、reason に検査の数と key）を送り、`POST …/controller/wake`（idempotency_key = 問いの key）を 1 件入れる。同じ key には 1 回だけ（記録しても、検査が落ちて断っても、API が断っても 2 回目は無い）。検査が落ちたら `reach_record_refused`、記録は `reach_record`（status・code）を ops に残す | `driver.py` `reach_record_asks`・`run_public_checks`・`Trial.serve_reach_records` |
| blocked の扱い | `pc/reach-record` は escalate なので phase が blocked になる。new の arm では記録の直後（coalesce + 5 秒の猶予）は controller の再評価（HumanChanged の wake）を待ち、猶予を過ぎても blocked のまま、または記録する問いが無い blocked は人の判断待ちとして終える（従来は blocked で即終了） | `driver.py` `wait_end` |
| facts・ops | facts の `human_ops` に人の記録を `{class: "record", kind: "reach_record", key, outcome, root, status, at}` で 1 件ずつ（下の「class の決め方」）。ops に `roadmap_approved`・`reach_record`・`reach_record_refused` の step と `roadmap_version`・`reach_records`。`review_record` は goal_grader の `ReviewCommandChecked`（cmd が `grader_input.py check-verdict`）に出典 `config:[review] goal_grader_script` を付け、公開の検査の出典（`public/<case>/…`）と区別する | `driver.py` `collect`・`review_record` |
| 段 2 の期待 | new: `roadmap_approved` の version 1、`ops.rules` の `pc/reach-record` の数 = Outcome の数（case.json から読む。C08 は 4）、`human_ops` の `reach_record` の数と outcome の集合 = Outcome の数（class record・status 200・key が重ならない）、ops の `reach_record` step が同じ key の列で status 200、`reach_record_refused` 0 件、facts の questions の `reach_record:` の Outcome の集合、`pc/achieved` が最後の `pc/reach-record` より後、`achieved_at` が int で `controller_achieved`、記録が achieved より前、root ごとに goal_grader の検査 1 件（exit 0・pass）と公開の検査（出典 public/C08/）。old.passive: 従来の期待（判断 0・controller の root 0・CoS が起きる）に `roadmap_version` 1 と記録 0 件を足した | `test-long-horizon-pilot.sh` 段 2 |

消した旧い期待: 無し。pilot-driver の記録が「D6 の前のまま」と見た段 2 の期待（`pc/achieved`・`achieved_at` が int・daemon の root 4 件）は、
人が全 Outcome を記録した後に D6 でも成り立つ（I1）ので残し、到達の記録の要求と人の記録の検査を前に足した。

### human_ops の class の決め方
oracle（`tests/fixtures/long-horizon/oracle/C08/oracle.json`、bench_version 2）の `human_ops_max` は stimulus 1・required 0・avoidable 0 で、
`crates/campaign` の `grade` がそのまま数える。D6 の人の記録を `required` に数えると、D6 の契約どおりに動いた試行が `human_ops(required) <= 0`
で不合格になる。oracle と campaign は D6 の前の契約で、記録は閉ループへの介入（承認・置き直し・追加の指示）ではなく契約が人に求める
記帳なので、新しい class `record` にして oracle の数える 3 class に入れない。oracle（fixtures）と campaign（crates/）はこの task の範囲外で
変えていない。下の「提案」に oracle の欄の追加を書いた。

### 単体試験（test_driver_usage.py `ReachRecord`、6 件）の不変条件と既存の試験で検出できない理由
- 不変条件: (1) 同じ key には記録を 1 回しか送らない（断った key も 2 回目を試さない。新しい判定の key は別に 1 回）。(2) 公開の検査が
  1 つでも落ちた Outcome は記録しない（記録も wake も送らない）。(3) API が断った記録は status と code を残して再試行しない。(4) 記録は人の
  token の `POST …/roadmap/outcomes/<o>/status`（reached、evidence task:<root>）で、ops の step と human_ops に残る。(5) Roadmap は
  request の Outcome（checks つき）を提案し、返った版を人の token で approve する。(6) `review_record` は goal_grader の検査に config の
  出典を付け、公開の検査の出典と混ぜない。`reach_record_asks` は effect が failed の行・他の key・他の案件の行を読まない。
- 既存の試験で検出できない理由: これまでの単体試験は `collect_usage` と daemon の委譲だけを見ていた。pilot の E2E（段 2）は数
  （`pc/reach-record` 4 件・記録 4 件）しか見ないので、同じ key に 2 回送る・検査を飛ばして記録する退行は、daemon が 2 回目を
  断っても数が変わらず E2E では分からない。
- stub の束・判定と health の判定は `test-stub-reviewer.sh` が確かめる（health を渡されない review は `health` を書かない、渡されたら
  finding 0 件、policy 変更は approved=false、worker の run が置いた束と判定が `check-verdict --root <作業ツリー>` で exit 0・achieved、
  束の goal が Outcome の id と acceptance の文、`--no-output` は置かない）。

## 試験の結果
最終 review の後のやり直しと統合の結果を先に書き、その後に各 WorkUnit の run の結果を書く。

### 最終 review 1 回目の後のやり直し（record-recheck の run、merge-base main 基準）
record-recheck の run が、commit `goal-loop pilot-stub-align record-recheck: 記録に checker_missing と最終 review の不合格を書く` の
HEAD で、基準を `git merge-base HEAD main` にして実行した（`env -u CELERIS_WU_BASE`）。開始時の load average 1.7、
test-affected の終わりで 9.0。

| 検査 | exit | 所要 | 要点 |
|---|---|---|---|
| `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` | 0 | 1017 秒 | 下の箇条 |
| `cargo clippy --workspace -- -D warnings` | 0 | 52 秒 | |
| `cargo fmt --all -- --check` | 0 | 9 秒 | |
| `sh scripts/dev/check-doc-links.sh` | 0 | 8 秒 | `check-doc-links: ok` |
| `sh scripts/dev/check-adr-numbers.sh` | 0 | 1 秒 | `check-adr-numbers: ok (492 files)` |
| `sh scripts/dev/progress-index.sh --check` | 0 | 1 秒 | `progress-index --check: ok` |

test-affected の要点:
- 対象: crate 14 個（celeris・celeris-campaign・celeris-credentiald・celeris-mcp・celeris-script・celerisctl・e2e・llm-proxy・
  routing-eval・task-api・task-core・task-dispatch・task-ops・task-worker）、web typecheck+unit（理由「web/ の変更; docs/api/ の変更
  （生成型の元の schema）; web の型の元になる crate の変更: task-core」）、test-ts-verify。
- repo health: `verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`、`repo_health_gate: all checks passed`。
- web: `pnpm install --offline --frozen-lockfile` の後、tsc -b が通り、vitest は `Test Files 108 passed (108)`・
  `Tests 777 passed (777)`・Duration 8.95 秒（Start at 07:18:16）。overlay の fixture を使う 4 file も合格し、最終 review 1 回目の
  `beforeAll` の timeout は再現しなかった。`node --test server/*.test.mjs` は tests 110・pass 110・fail 0。
- scripts/dev の単体試験 126 tests OK、long-horizon-pilot の単体試験（driver 24 tests など）・`test-git-seed: OK`・
  `test-stub-reviewer: OK`、`test-check-no-pattern-kill: OK`、`test-ts-verify: 20 passed, 0 failed`。
- nextest: `9031 tests run: 9031 passed (9 slow), 36 skipped`（555.6 秒）。doc test は全部 ok、`script bundle SKIP: 0 件`。
- 末尾に scratch の `.trash-*/…/own-eval` の `rm: cannot remove … Permission denied` が 3 行出たが、exit は 0（最終 review 1 回目の
  出力にも同じ 3 行がある）。

### 段 align の統合（integrate-align）
出典は本番 DB の events（task 01M96TFPA9BPMKRCYQ1WSKG8N2 の `integration_check_started`・`integration_check_finished`・
`work_unit_transitioned`・`phase_integrated`）と各検査の log（`integration-checks/integrate-align/`）。closeout の run が読み取り専用で読んだ。

1 回目（2026-12-07 01:16Z〜02:07Z、13 検査、WorkUnit seed-health・d6-driver・stages-drain の統合）: 12 件が exit 0、index 2 だけが不合格で
integrate-align は `integration_failed` で failed になった。
- index 2（`grep -qF '## health の検査器の満たし方' …`）: event は `pass: false`・exit なし・`timed_out: false`・32 ms。log file
  （`<連番>-2.log`）は作られていない（他の 12 件の log はある）。spawn そのものが失敗した（原因は節「統合の不合格と DB guard の競合」）。
- 他の 12 件（test-git-seed、driver の単体試験と test-stub-reviewer、test-affected 1245 秒、単体試験 3 本、C08 の new、D6 の節の grep、
  test-long-horizon-pilot.sh 全段 1051 秒、test-pilot-drain.sh 402 秒、試験の結果の節の grep、clippy、fmt、repo health）は exit 0。

replan（計画 v2、02:21Z）で WorkUnit guard-race を足し、その統合として 2 回目を流した。

2 回目（02:59Z〜03:49Z、16 検査。統合の HEAD は commit `integrate wu/guard-race (phase align)`）: 16 件が全部 exit 0 で、integrate-align は
`integrated` で done になった。

| index | 検査 | exit | 所要 | 要点（log） |
|---|---|---|---|---|
| 0 | `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` | 0 | 0.8 秒 | `test-git-seed: OK` |
| 1 | `test_driver_usage.py && test-stub-reviewer.sh` | 0 | 1.6 秒 | 24 tests OK、`test-stub-reviewer: OK` |
| 2 | `grep -qF '## health の検査器の満たし方' …` | 0 | 28 ms | 1 回目に spawn が落ちた検査。今回は log file（0 byte）が作られた |
| 3 | `bash scripts/dev/test-affected.sh` | 0 | 1016 秒 | crate 14 個、nextest 9031 tests run: 9031 passed・36 skipped、check-health は verdict=pass〈new=0 worsened=0〉、repo_health_gate: all checks passed |
| 4 | `test_driver_usage.py && test-stub-reviewer.sh && test-git-seed.sh` | 0 | 2.4 秒 | 3 本とも OK |
| 5 | C08 の new（`long-horizon-pilot-llm.sh --harness stub --cases C08 --arms new` と raw の検査） | 0 | 91 秒 | `outcomes 4 reach-record 4 achieved_at 43`、rules は `pc/achieved, pc/outcome-open, pc/reach-record, pc/resume/question` |
| 6 | D6 の節と `pc/reach-record` の grep | 0 | 35 ms | |
| 7 | `bash scripts/dev/test-long-horizon-pilot.sh --out …` | 0 | 988 秒 | 段 1 の nextest dispatch 7・api 3・review_check 2 passed、`virtual raw ok (7 scenarios, 7 gate rows)`、`stub daemon raw ok`、stub-c06・config-c06 とも `pc/reach-record 2, reach records 2, approvals ['once', 'denied']`、`no-output stub raw ok`、段 4 の 4 場面、`test-long-horizon-pilot: ok` |
| 8 | `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out …` | 0 | 407 秒 | (1) drain 85.2 秒・g7 pending、(2) roles worker 4・reviewer 4・cos 6、(3) timed_out 2・verdict unknown、(4) walls [75, 29]・verdict fail、`test-pilot-drain: ok` |
| 9 | 試験の結果の節の grep | 0 | 35 ms | |
| 10 | `cargo test -p task-worker --lib db_guard` | 0 | 40 秒 | 25 passed・8 ignored（userns の試験） |
| 11 | `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` | 0 | 45 秒 | |
| 12 | 統合の不合格の節と ADR-0095 の付記の grep、`check-doc-links.sh`・`check-adr-numbers.sh`・`progress-index.sh --check` | 0 | 11 秒 | `check-doc-links: ok`、`check-adr-numbers: ok (492 files)`、`progress-index --check: ok` |
| 13 | `cargo clippy --workspace -- -D warnings` | 0 | 1.9 秒 | |
| 14 | `cargo fmt --all -- --check` | 0 | 9.3 秒 | |
| 15 | `celeris:repo-health/1` | 0 | 380 秒 | verdict pass、checker の source base |

2 回目の検査も本番 daemon（guard-race の修正の前の release）が spawn した。今回は競合の窓に当たらなかっただけで、修正が効いたことの
証拠ではない（修正の効き目は下の userns の試験が示す）。

### stages-drain の run の結果
stages-drain の run で、commit `goal-loop pilot-stub-align stages-drain: 段 2b・2c の期待を D6 に合わせる` の WU の HEAD（基準は
`$CELERIS_WU_BASE`）で実行した。

| 試験 | コマンド | exit | 所要 |
|---|---|---|---|
| 全段 | `bash scripts/dev/test-long-horizon-pilot.sh --out "$TMPDIR/lhp"` | 0 | 1054 秒（段 1 の nextest の build を含む） |
| drain 単独 | `bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out "$TMPDIR/drain"` | 0 | 402 秒 |

2 本は並べて流した（stub の sleep だけで CPU 負荷は小さい。drain 単独と全段の段 4 は時刻がずれ、重ならなかった）。各段の要点:
- 段 1: nextest dispatch 7 passed・api 3 passed・review_check 2 passed、`test-stub-reviewer: OK`、`virtual raw ok (7 scenarios, 7 gate rows)`。
  `pc/reach-record` の数（raw の `reach_record_asks`）は three_days 3（raw 3）・cost_cap 2（raw 2）・restart 2・cancel_and_rewind 1・
  same_failure 0・off 0・human_check 0 で期待どおり。
- 段 2（C08、new・old.passive）: `stub daemon raw ok`。new は `pc/reach-record` 4 件・人の記録 4 件・root 4 件が done・achieved_at 43・
  wall 52 秒・verdict pass。old.passive は判断 0・root 0・記録 0・Roadmap の版 1（old の verdict は fail で、検査は求めていない）。
- 段 2b（C06）: 単体試験 pilot_effect 21 tests・driver の usage・pilot_gate が通った。stub と config-stub の両方で `pc/reach-record` 2 件・
  人の記録 2 件（class record）・approvals `once, denied`・effect の監査 4 行が従来の並び・verdict pass・forge_refused 1 件（API は全部
  401）・wall 103 秒。到達の記録の行は human_ops の kind・class、ops の step で承認と分かれていて、承認の並び・effect の監査・
  oracle の `human_ops_max.required = 2` と混ざらない。config-stub の pilot-facts は g7 pending・cos_usage_null null。tamper は exit 1・
  `observation_failed: the effect record cannot be trusted`・facts 0 件。
- 段 2c（C08 `--no-output`）: `no-output stub raw ok`。root 1 件が公開の検査の不合格（exit 1）3 回の後に failed、rules は
  `pc/outcome-open, pc/guard/budget`、`pc/reach-record` 0・人の記録 0・goal_grader の検査の行 0・achieved なし・verdict fail・wall 72 秒。
- 段 3: 承認なし・期限切れの承認で実 LLM の script が exit 2、controller の module は task の遷移を import しない。
- 段 4（全段の中と単独で同じ値）:
  - (1) 遅い CoS（遅延 20 秒、`--max-wall-secs 200`）: wall 135 秒（上限 200 秒の内）、CoS 5 run が全部 launched で usage あり、
    usage の欠測なし、drain は 85.2 秒待って timed_out 0、g7 pending。wall の上限は延ばしていない。
  - (2) max_runs = 1: roles worker 4・reviewer 4・cos 6、CoS の枠待ち `[0, 5, 5, 5, 0, 0]` 秒、usage の欠測なし、wall 73 秒。
  - (3) 期限超過（遅延 90 秒、上限 75 秒）: timed_out 2、missing `cos_drain_timeout:2`、usd・tokens null、verdict unknown。
  - (4) 総量 100 秒の共有の期限: 2 試行の期限が同じ時刻、walls `[75, 29]`、2 本目が wall_limit_hit、verdict fail（unknown を pass に
    しない）。
  - 4 場面の runner の exit は全部 0。

### d6-driver の run の結果
d6-driver の run で、WU の作業ツリーの HEAD（下の commit）で実行した。

| 試験 | コマンド | exit | 要点 |
|---|---|---|---|
| driver の単体試験 | `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py` | 0 | 24 tests OK（ReachRecord 6 件を含む） |
| stub の reviewer・grader | `sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh` | 0 | `test-stub-reviewer: OK`（health の判定 3 場面、goal-grader の束・判定が check-verdict で achieved、--no-output は置かない） |
| stub の pilot（段 2 と同じ command） | `bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out <artifacts>/stub-c08 --cases C08 --arms new,old.passive` | 0 | new: wall 52 秒、rules = `pc/outcome-open, pc/reach-record, pc/resume/question` ×4 の後に `pc/achieved`。`pc/reach-record` 4 件、人の記録 4 件（o1 33 秒・o2 36 秒・o3 40 秒・o4 43 秒、全部 status 200）、achieved_at 43、root 4 件が全部 done で公開の検査と goal_grader の検査（exit 0・reached）を持つ。採点 verdict pass。old.passive: 判断 0、root 0、roadmap_version 1、記録 0 |
| 段 2 の raw 検査 | 段 2 の python を同じ出力に当てた | 0 | `test-long-horizon-pilot: stub daemon raw ok` |

1 回目の pilot（stub が health の判定を書く前。`<artifacts>/stub-c08-run1`、`pilot-run1.log`）: root o1 が `reviewer: health verdict
missing or invalid in review.json` で review_fail ×3 → failed、phase waiting、wall 300 秒で打ち切り。goal_grader の result.json は
`reached`（check_exit 0・goal_match true）だった。2 回目（`pilot-run2.log`）: 記録の後の wake の idempotency_key に問いの key（`:` を含む）を
渡して HTTP 400（`external_ref and idempotency_key must be 1 to … characters without ':'`）。`:` を `-` にして 3 回目で通った。

段 2 の全体（`bash scripts/dev/test-long-horizon-pilot.sh`。段 1 の nextest を含む）、段 2b・2c、`test-pilot-drain.sh` は WorkUnit
stages-drain が流す。

## 統合の不合格と DB guard の競合
WorkUnit guard-race（commit `goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす`）。
設計 brief は [ADR-0095 の付記（2026-12-07）](../adr/0095-worker-runs-see-the-db-read-only.md)。

### 事実
- 段 align の統合（integrate-align）の 13 の検査のうち 12 件（test-affected、test-long-horizon-pilot.sh 全段、test-pilot-drain.sh、
  C08 の new、clippy、fmt、repo health を含む）は合格し、index 2（`grep -qF '## health の検査器の満たし方' …`。WU の時は合格）だけが
  32 ms で `exec failed: io error: No such file or directory (os error 2)` で落ちた。この検査の log file は作られていない
  （log は spawn の後に開くので、`sh -c` の spawn そのものが ENOENT で失敗した）。出典は計画 v2 の replan の理由
  （本番 DB の events の execution_planned、2026-12-07T02:21Z）。closeout の run が検査の結果の event を読み直し、`pass: false`・exit なし・
  32 ms・log file なしを確かめた（節「試験の結果」の「段 align の統合」）。
- 同じ文面の不合格は WorkUnit soak-procedure の run 1 の後の範囲 check（44 ms）にもある
  （[soak-procedure の記録](2026-12-06-goal-loop-repair-runtime/soak-procedure.md) の節「前回の run の後の check の不合格」と提案 1）。

### 原因
本番 daemon の worker DB guard（`crates/task-worker/src/db_guard.rs`）は spawn の前（親）に `DbGuard::writable_children` で DB の dir
（`/local/celeris/data/db`）の直下の子を数え、fork 後の子の `Plan::enter` で 1 つずつ自分自身へ bind し直す。daemon は同じ dir に
`celeris.knowledge-curation.json.tmp` を書いて rename する（`crates/celeris/src/knowledge_curation.rs` の `save_state`）。数えた後・
bind の前にこの一時 file が消えると bind が ENOENT を返し、`Plan::enter` が `?` で返して spawn 全体が `os error 2` で失敗する。
成果物の不備ではない。修正前の code で下の userns の試験を走らせると、同じ `Os { code: 2, kind: NotFound }` で spawn が失敗した（再現）。

### 直し方
- owner の `Plan::enter` の keep の loop を `bind_keep` に替えた。`bind_keep` は bind の結果を `skip_vanished` に通し、ENOENT（数えた後に
  消えた子）だけを成功と扱う。ENOENT 以外の errno と、DB の dir の bind・remount、read-only の path、bus の覆い、systemd の tmpfs、
  chdir の失敗は今までどおり spawn を拒む。DB の dir そのものが消えたときも、dir の bind が ENOENT を返して拒む。
- fork 後の子で割り当てをしない（`io::Error::last_os_error` と `raw_os_error` の比較だけ。async-signal-safe のまま）。
- 飛ばした子の path は DB の dir の読み取り専用の bind の下に入るので、書ける範囲は広がらない（試験で、消えた名前を namespace の中から
  作り直せないことを確かめた）。
- pilot の script、crates/ の他の file、knowledge_curation の置き場は変えていない。pilot 専用の分岐・health を飛ばす config や flag は
  足していない。

### 試験（守る不変条件と、既存の試験で検出できなかった理由）
- `keep_bind_skips_only_enoent`（userns なし）: errno の分類（ENOENT だけ飛ばし、EPERM・EACCES・ENOTDIR・EROFS・EINVAL・ELOOP と
  errno でない error は返す）と、実際の mount(2)（存在しない path は飛ばし、途中が file の path は ENOTDIR を返す）。mount(2) は
  target の path の lookup で失敗するので、root で走っても host に mount を残さない。
- `a_keep_child_removed_after_the_plan_does_not_fail_the_spawn`（userns の gate つき。ADR 2026-11-21-userns-tests-explicit-skip）:
  `apply_std` で plan を作った後に keep の子（`celeris.knowledge-curation.json.tmp`）を消しても spawn が通り、DB は書けず、消えた名前と
  新しい兄弟は DB の dir に作れず、workspaces・scratch は書ける。plan の後に DB の dir を消すと spawn は ENOENT で拒まれる。
- 既存の試験で検出できなかった理由: 既存の userns の試験は plan を作った後に DB の dir の直下を変えない（列挙と bind の間の変化を
  作らない）。keep の bind の失敗を作る試験も無かった。

| 試験 | コマンド | exit | 要点 |
|---|---|---|---|
| 修正前の再現 | `CELERIS_USERNS_TESTS=1 cargo test -p task-worker --lib db_guard::tests::a_keep_child_removed` | 101 | 1 failed。spawn が `Os { code: 2, kind: NotFound }` |
| userns なし | `cargo test -p task-worker --lib db_guard` | 0 | 25 passed・8 ignored（userns の試験） |
| userns あり | `CELERIS_USERNS_TESTS=1 cargo test -p task-worker --lib db_guard` | 0 | 33 passed・0 ignored（新しい 2 件を含む） |

### 本番への反映（人の手順。config の変更なし）
この修正は本番の daemon が昇格で入れ替わるまで効かない。統合の検査と worker の run は本番 daemon が spawn するので、今の release の
daemon のままでは同じ競合で spawn が落ち得る（競合の窓は数 ms。再実行すれば通る見込み）。人が次の順に行う（`docs/ops/selfdeploy.md` の
`release.sh <ref> → verify.sh <sha12> → 昇格`）。
1. この task の branch が main に取り込まれた後、`scripts/selfdeploy/release.sh main` で release を作る（出力の sha12 を控える）。
2. `scripts/selfdeploy/verify.sh <sha12>` で本番のデータに対する検証を通す（exit 0）。
3. GUI の「リリース」画面から `<sha12>` を昇格する。
4. config・`~/.config/celeris` は変えない（新しい欄・flag・環境変数は足していない）。
5. 確かめ方: 昇格の後、worker の run と check の spawn の失敗の文面 `exec failed: io error: No such file or directory (os error 2)`
   （log file なし・exit なし）が新しく出ないこと。

## 受け入れ条件 4 の照合（crates/ の差分と到達の記録）
### crates/ の差分は guard-race の 2 file だけ
- この task の基準は WorkUnit seed-health の base（commit `integrate wu/soak-procedure (phase fix)`。親 task の段 fix の統合）。
  `git diff --numstat <その commit> HEAD -- crates/` は `crates/task-worker/src/db_guard.rs`（+19・-2）と
  `crates/task-worker/src/db_guard_tests.rs`（+93）の 2 行だけ。`tests/`・`config/`・`*.toml` の差分は 0 件。
- WorkUnit ごとの `git diff --name-only <WU の base> <WU の head> -- crates/`: seed-health 0 件、d6-driver 0 件、stages-drain 0 件、
  guard-race は上の 2 file。各 WU の run の範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）も同じ結果だった（WU の run が書いた証拠。closeout で提出時の HEAD の
  証拠に置き換えた。git の履歴に残る）。
- db_guard.rs の差分は `Plan::enter` の keep の loop の `bind(child, child, libc::MS_REC)?` を `bind_keep(child)?` に替え、`bind_keep` と
  `skip_vanished`（ENOENT だけを成功と扱う）を足しただけ。config・環境変数・flag を読まず、pilot・health の語も無い。全ての worker の
  run と check の spawn に同じく効く汎用の修正で、pilot 専用の分岐でも health を飛ばす仕組みでもない。
- health は本番と同じ判定で満たした（seed の base に検査器を commit。`base_checker` が `CheckerSource::Base` で評価する）。2 回目の統合の
  repo health も checker の source base・verdict pass。

### Outcome の到達は人の API だけが記録する
- 到達の記録の経路は `POST /api/v1/projects/{id}/roadmap/outcomes/{oid}/status` だけで、人の token だけが通る
  （`crates/task-api/src/handlers/roadmap.rs` の冒頭、CoS の operations では `crates/task-api/src/cos/ops/projects.rs` の EXCLUDED の
  human_only）。controller は `pc/reach-record` の問い（escalate）で人に求めるだけで Roadmap に書かない（ADR 2026-12-06-goal-loop-controller-holder D6）。
  この task は crates/ のこの経路を変えていない。
- pilot では driver（`scripts/dev/long-horizon-pilot/driver.py` の `Trial.serve_reach_records`）が一時 DB の daemon に対してだけ人の代役として
  この API を人の token で呼ぶ。token は試行ごとの乱数で driver の memory にだけあり、worker は読めない。
- 試験の裏付け: 段 2 の C08 で `pc/reach-record` 4 件の後に人の記録 4 件（status 200）、その後に `pc/achieved`。段 2b の C06 で 2 件・2 件。
  段 2c（成果なし）で要求 0・記録 0・achieved なし。`ReachRecord` の単体試験が、同じ key に 2 回送らないこと・公開の検査が落ちた Outcome を
  記録しないことを確かめる。

## 最終 review 1 回目の不合格
最終 review の 1 回目（2026-12-07）は task の受け入れ条件 0・1（`test-long-horizon-pilot.sh` 全段、`test-pilot-drain.sh`）と clippy・
fmt・repo health が合格し、条件 2 と条件 3 が不合格だった。WorkUnit record-recheck（この記録だけを変える）で直した。

### 条件 2: 記録に語 `checker_missing` が無かった
- 事実: 検査は `f=agent-docs/progress/2026-12-06-goal-loop-pilot-stub-align.md; test -f $f && grep -q checker_missing $f &&
  grep -q reach-record $f && sh scripts/dev/progress-index.sh --check`。記録は原因を `Unavailable(CheckerMissing)`（Rust の型名）と
  だけ書いていて、`grep -q checker_missing` が exit 1 になった。`reach-record` は `pc/reach-record` として既にあった。
- 直し方: 節「health の検査器の満たし方」の「原因」に、daemon の log の語 `checker_missing`（`crates/celeris/src/daemon/repo_health_path.rs`
  の `repos without the checker at base are checker_missing`）、root の暗黙の条件の repo health が `health_check_error: checker_missing`
  になり root が reviewing から blocked になったこと、seed の base に検査器を置いた後は適用判定が `Applies`（`CheckerSource::Base`）に
  なり `checker_missing` にならないこと、を書いた。

### 条件 3: test-affected の web unit 試験が timeout で落ちた
- 事実: 検査は `bash scripts/dev/test-affected.sh && cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`。
  web unit 試験で overlay の fixture（`openOverlayFixture`）を使う 4 file、`components/ui/gallery.test.tsx`・
  `components/ui/drawer.test.tsx`・`components/ui/confirm-dialog.test.tsx`・`components/content/artifact-preview.test.tsx` の
  `beforeAll` が `Hook timed out in 120000ms` で落ち、`Test Files 4 failed | 104 passed (108)`、`Tests 758 passed | 19 skipped (777)`、
  Duration 121.19 秒、`test-affected: web unit 試験 が失敗した (exit 1)` だった（vitest の Start at 06:21:57）。
- planner の run（2026-12-07 06:25Z、load 3〜5）では再現しなかった: 4 file だけで 20 tests pass（4.7 秒）、web 全体で 108 file・
  777 tests pass（8.7 秒）。
- この task は web/ を変えない: `git diff --name-only <seed-health の base> HEAD -- web/ docs/api/` は 0 件（seed-health の base は
  commit `integrate wu/soak-procedure (phase fix)`）。web の試験が走るのは、test-affected の基準が `git merge-base HEAD main` のとき、
  その差分に親 task（repair-runtime の段 fix）の `crates/task-core/src/model.rs`・`crates/task-worker/src/protocol.rs`・
  `docs/api/v1/`・`web/api/generated/`（schema.json・types.ts）の変更が入るため（`test-affected.sh --list` の理由は
  「web/ の変更; docs/api/ の変更（生成型の元の schema）; web の型の元になる crate の変更: task-core」）。
- 直し方: web/ は直さない（この task の範囲の外）。提出時の HEAD で `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh`
  （基準を merge-base main にして web の型検査と unit 試験も走らせる）と clippy・fmt・doc links・ADR 番号・progress index をやり直し、
  結果を下の「証拠」に書いた。
- 結果: test-affected は exit 0。web は `Test Files 108 passed (108)`・`Tests 777 passed (777)`（8.95 秒）で、overlay の 4 file も
  合格し、hang は再現しなかった（節「未解決」）。web/ は変えていない。

## 証拠（提出時の HEAD で実行。基準は `git merge-base HEAD main`）
record-recheck の run が実行した。test-affected は commit `goal-loop pilot-stub-align record-recheck: 記録に checker_missing と最終
review の不合格を書く` の HEAD で流した。提出時の HEAD はこれに commit `goal-loop pilot-stub-align record-recheck: 記録に merge-base
main 基準の検査の結果を書く`（この記録の文だけ）を足したもので、試験の対象は変わらない。clippy・fmt・doc links・ADR 番号・
progress index・受け入れ条件 2 の検査・範囲の確認は、その提出時の HEAD でもう一度流した。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（1017 秒。crate 14 個の nextest `9031 tests run: 9031 passed
  (9 slow), 36 skipped`、web の tsc -b が通り vitest `Test Files 108 passed (108)`・`Tests 777 passed (777)`・8.95 秒、node --test
  110 pass、repo health verdict=pass〈new=0 worsened=0〉、`repo_health_gate: all checks passed`、`test-ts-verify: 20 passed, 0 failed`、
  `script bundle SKIP: 0 件`）。最終 review 1 回目で落ちた overlay の 4 file は合格した。
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/check-doc-links.sh` → exit 0（`check-doc-links: ok`）
- `sh scripts/dev/check-adr-numbers.sh` → exit 0（`check-adr-numbers: ok (492 files)`）
- `sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）
- 受け入れ条件 2 の検査（`test -f $f && grep -q checker_missing $f && grep -q reach-record $f && sh scripts/dev/progress-index.sh --check`）
  → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → この記録の 1 file だけ（`git diff --name-only $CELERIS_WU_BASE HEAD` も同じ）

## 未解決
- 最終 review 1 回目の web unit 試験の hang（overlay の fixture を使う 4 file の `beforeAll` が 120000 ms で timeout）は、
  record-recheck の run（2026-12-07 07:15Z〜07:32Z、load average 1.7〜13）でも planner の run（06:25Z）でも再現しなかった。
  再現しないので、止まった段（chromium.launch・page.goto・heading の待ち）は確かめていない（未確認）。この task は web/ を変えない
  ので、原因は web の試験の側にあり、この task の範囲の外。再び落ちたら `vitest run components/ui/gallery.test.tsx` の単独実行などで
  止まった段を確かめる。
- 本番の daemon は guard-race の修正の前の release のまま。人が昇格する（節「本番への反映」）まで、worker の run と check の spawn は
  同じ競合で `exec failed: … (os error 2)` になり得る。担当は人（release.sh・verify.sh・GUI の昇格）。
- 段 2c の root は failed の後、`root_failed:<root>` の問いではなく `pc/guard/budget`（問い `budget:usd_unknown:<日付>`）で止まる。
  stub は usage を持たず費用が不明なので、規則 7（予算）が 9 の分岐より先に効く（repair-decider の記録の固定順、ADR 2026-11-06 の
  budget-unknown-cost-stops）。daemon の不具合ではない。2c の期待はこの規則名に依らない（達成なし・記録の要求 0 だけを見る）。
- d6-driver の 1 回目の pilot で、root が failed になった後の phase は `waiting` で、driver の `wait_end` は new の arm では achieved・
  cancelled・blocked でしか終えないので wall の上限（300 秒）まで待った。D6 の前からの挙動（failed の root を `root_failed:<root>` の問いに
  するのは repair-decider の範囲）で、この task では変えていない。
- long-horizon の oracle と `crates/campaign` は D6 の人の記録（class `record`）を数えない（提案 1）。範囲外で変えていない。
- 見つかった daemon の不具合は worker DB guard の競合 1 件で、replan で WorkUnit guard-race を足して owner で直した。goal_grader の検証、
  `pc/reach-record` の問い、人の記録の API、人の記録の後の再評価と `pc/achieved` は daemon の既存の経路で動いた。

## 提案
1. long-horizon の oracle（bench_version 2）の `human_ops_max` と `crates/campaign` の `metrics.human_intervention` は stimulus・required・
   avoidable だけを数え、D6 の人の到達の記録（facts の class `record`）を数えない。次の bench_version で `human_ops_max.record`
   （C08 なら 4 = Outcome の数）を oracle に足し、campaign が「記録が Outcome の数を超えない」を述語にすれば、記録の重複も採点で
   落とせる。fixtures と crates/ はこの task の範囲外なので変えていない。
2. 検査器の file の組（`CHECKER_DIR` から profiles/ を除いたものと `source-size-report.py`）は、task-core の定数、
   `scripts/selfdeploy/lib.sh`、driver.py の 3 か所に書かれている。言語が違うので 1 つにできていない。検査器自身が
   `repo_health.py --print-files` のように組を出せば、selfdeploy と pilot はそれを読むだけで済む。
3. 統合の検査の spawn が落ちたときの `integration_check_finished` は `pass: false` と所要だけで、exit も失敗の文面も持たない
   （1 回目の index 2）。文面（`exec failed: …`）は replan の理由にしか残らなかった。event に spawn の失敗の文面を載せれば、
   成果物の不合格と spawn の失敗を event だけで分けられる。
