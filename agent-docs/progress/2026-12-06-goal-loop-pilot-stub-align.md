---
title: pilot の stub の段（test-long-horizon-pilot.sh 段 2・2b・2c と test-pilot-drain.sh）を health の検査器と D6 の契約に合わせる
tasks: [01M96TFPA9BPMKRCYQ1WSKG8N2]
status: running
updated: 2026-12-06
---
# pilot の stub の段を health の検査器と D6 の契約に合わせる

完了日: 未完了（WorkUnit seed-health のみ完了。d6-driver・stages-drain・closeout は未着手）

## 変更
- `goal-loop pilot-stub-align seed-health: pilot の seed の base に repo health の検査器を入れる` —
  `scripts/dev/long-horizon-pilot/driver.py` の `make_git_seed` が `copy_health_checker` で driver 自身の repo の
  `scripts/dev/repo-health/`（`profiles/` と `__pycache__` を除く）と `scripts/dev/source-size-report.py` を seed に写し、
  初回 commit に入れる。`scripts/dev/long-horizon-pilot/test-git-seed.sh` が (a) seed の base に `repo_health.py` と
  `source-size-report.py` があり `profiles/` が無いこと、(b) stub の commit の後に base の検査器を `git archive` で一時 dir に
  出し、daemon と同じ引数（`--repo --base <初回 commit> --head main --policy-version 1 --out`）で起こすと exit 0・
  `summary.verdict = pass`・`policy.source = builtin` になること、を確かめる。crates/ と tests/fixtures/ は変えていない。

## health の検査器の満たし方

### 原因
一時 daemon は `--release` なしで起動するので同梱の検査器を持たない（`crates/celeris/src/daemon/repo_health_path.rs`）。
driver の `make_git_seed` が作る seed（`tests/fixtures/long-horizon/public/<case>/repo-seed` の写し。README.md と
minichunk.py だけ）の base に `scripts/dev/repo-health/repo_health.py` が無いので、`task_core::required_checks::health::applicability`
が `Unavailable(CheckerMissing)` を返し、root が blocked になる。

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

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
seed-health の提出時の HEAD で実行（closeout が統合後の HEAD で実行し直す）。
- `bash scripts/dev/test-affected.sh` → exit 0（long-horizon-pilot の単体試験 308 件 OK、test-git-seed: OK、
  test-stub-reviewer: OK、check-health は verdict=pass、repo_health_gate: all checks passed）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変更は上の 3 file だけ

## 未解決
- daemon を使う段（test-long-horizon-pilot.sh 段 2・2b・2c、test-pilot-drain.sh）は D6 の合わせ（WorkUnit d6-driver）の後に
  stages-drain が流す。seed-health では daemon を起こしていない（checker_missing が解けることは、daemon と同じ検査器の
  起こし方と同じ引数で確かめた）。

## 提案
- 検査器の file の組（`CHECKER_DIR` から profiles/ を除いたものと `source-size-report.py`）は、task-core の定数、
  `scripts/selfdeploy/lib.sh`、driver.py の 3 か所に書かれている。言語が違うので 1 つにできていない。検査器自身が
  `repo_health.py --print-files` のように組を出せば、selfdeploy と pilot はそれを読むだけで済む。
