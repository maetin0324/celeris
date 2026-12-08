---
title: pilot-loop / review-fix — fixtures に bytecode を書かない import と goal-grader の写し先 trials/<trial>/goal-grader/<o>/
tasks: [01M991CERW11MWV2QSNN4GF27X]
status: done
updated: 2026-12-08
---
# pilot-loop / review-fix（WU）

plan v3 の final review の不合格 2 件（Task の受け入れ条件 4 と 1）を owner で直した。基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。

## 結論
- 条件 4: `scripts/dev/goal-loop-eval/negative.py` と `test_grader_input.py` が `sys.dont_write_bytecode = True` を持つようにした。python の試験を先に流しても
  `tests/fixtures/long-horizon` の下に `__pycache__` ができず、その後の `long_horizon_public_contract`（14 件）が通る。
- 条件 1: `driver.py` の collect は goal-grader の写しを `--out/trials/<trial>/goal-grader/<o>/` に書く。受け入れ条件 1 と同じ command が exit 0 になった。
- ADR D4 の置き場と取り込み先は、ADR の末尾の付記 2026-12-08（review-fix）で直した。

## commit（件名）
- pilot-loop review-fix: fixtures に bytecode を書かない import と goal-grader の写し先 trials/<trial>/goal-grader/<o>/
- pilot-loop review-fix: ADR D4 の付記と進捗に原因・直した所・check の結果を書く
- pilot-loop review-fix: 進捗に文書の検査の結果を書き、試行の id を hash と読まれない形にする

## 実装前 brief
1. 根本原因:
   - 条件 4: `negative.py` の `import_path` と `test_grader_input.py` の `load_module` が `importlib` で `tests/fixtures/long-horizon/grader/check_outcome.py` を
     読む。`python3 -I` は `-B` を含まないので、`grader/__pycache__/check_outcome.cpython-*.pyc` が fixtures の下に書かれる。
     `crates/campaign/tests/long_horizon_public_contract.rs` の `long_horizon_public_contract_manifest_covers_all_fixtures` は fixtures の全 file を
     `oracle/MANIFEST.sha256` と比べるので、pyc が MANIFEST に無い file として落ちる。症状は Rust の試験に出るが、原因は python の import の側にある。
     final review は python の試験（条件 2）を test-affected（条件 4）より先に流したので落ちた。統合の検査は順が逆だったので通っていた。
   - 条件 1: `driver.py` の collect が `copy_goal_grader` の写し先を `--out/goal-grader/<trial>/` にしていた。写しは
     `goal-grader/<trial>/o1/result.json` で 1 段深く、受け入れ条件の glob `goal-grader/*/result.json` に一致しなかった（file は在り、reached だった）。
2. 責務 owner: bytecode は fixtures を import する 2 file（`negative.py`、`test_grader_input.py`）。写し先は `driver.py` の `collect`。
3. 既存の再利用先: `holdout.py`・`patterns.py`・`test_holdout.py`・`test_patterns.py`・`repo-health/repo_health.py` の `sys.dont_write_bytecode = True`。
   写し先は既存の `trials/<trial>/repo` の隣に置き、`copy_goal_grader` はそのまま使う。
4. 選択肢:
   - (a) 2 file に `sys.dont_write_bytecode = True` を置く（採用。先例と同じで、import する側が責任を持つ）。
   - (b) Rust の試験が `__pycache__` を除く、MANIFEST に足す、`.gitignore` に頼る（不採用。Rust の試験・MANIFEST は変えない範囲で、契約を弱める）。
   - (c) 試験の command に `-B` を足す（不採用。command は人と review が書くもので、owner でない）。
   - 写し先は (d) `trials/<trial>/goal-grader/<o>/`（採用。root の成果物 dir と同じ相対形で、試行の raw が 1 dir にまとまる）と、
     (e) 受け入れ条件の glob を変える（不採用。条件は計画が決めたもので、WU が変えない）を比べた。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: `--out/goal-grader/<trial>/` への書き込み（旧い写し先。読み手は `test-real-llm-entry.sh` の (2) だけで、同じ変更で直した）。
   旧い写し先を消す処理や読み替えの分岐は置かない。
7. 不変条件と試験:
   - fixtures を import しても `tests/fixtures/long-horizon` の下に `__pycache__` ができない:
     `test_grader_input.py` の `test_importing_check_outcome_writes_no_bytecode_under_fixtures`、`test_negative.py` の
     `FixturesStayClean.test_case_b_writes_no_bytecode_under_fixtures`（case (b) の `cases_long_horizon` を同じ process で流す）。
   - goal-grader の写しは `trials/<trial>/goal-grader/<o>/` にだけある: `test-real-llm-entry.sh` の (2)（新しい path、受け入れ条件と同じ glob、
     `--out/goal-grader/` が無い）。

## 試験を足した理由
守る不変条件は上の 7 のとおり。既存の試験が検出できなかった理由: python の試験は fixtures の file の一覧を見ない。Rust の契約の試験は、
python の試験より後に流れたときにしか落ちない。2 つの試験は、同じ process の中で import した後に fixtures の下を見る。
`sys.dont_write_bytecode = True` の行を 2 file から消すと、2 つとも FAIL になり、`grader/__pycache__` ができることを確かめた（確かめた後に pyc は消し、行を戻した）。
`test-real-llm-entry.sh` の (2) は、前は `goal-grader/<trial>/o1/` という旧い path を直に読んでいたので、受け入れ条件の glob との食い違いを検出できなかった。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行）
0. negative.py と test_grader_input.py が `sys.dont_write_bytecode = True` を持ち、python の試験の後に fixtures の下に `__pycache__` が無い
   - `for f in scripts/dev/long-horizon-pilot/test_*.py; do python3 -I "$f" || exit 1; done && for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done`
     （Task の条件 2 と同じ）: exit 0、11 file とも `OK`（goal-loop-eval の test_grader_input 25 件・test_negative 32 件を含む。どちらも足した 1 件を含む）。
     その後の `find tests/fixtures/long-horizon -name __pycache__` は 0 件。
   - 続けて `cargo nextest run -p celeris-campaign --test long_horizon_public_contract`: exit 0、`14 tests run: 14 passed`（final review の順の再現）。
1. driver.py が goal-grader の写しを `--out/trials/<trial>/goal-grader/<o>/` に書き、`--out/goal-grader/` を書かない
   - 下の 2 の out の中身: `trials/<試行の id>/goal-grader/o1/` に `bundle.json`・`verdict.json`・`result.json`・`check.txt`。`--out` の直下は
     `arm-map`・`facts`・`grade`・`ops`・`pilot-budget.json`・`trials` で、`goal-grader/` は無い。
2. 受け入れ条件 1 と同じ config-stub の command が exit 0
   - `r=agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md; c=$(sed -n 's/^PIVOT_CASE=//p' $r); o="${TMPDIR:-/tmp}/glr-cstub-fix"; bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out "$o" --cases "$c" --arms new && python3 -I -c "…rglob('goal-grader/*/result.json')…" "$o"`:
     exit 0（131 秒）。glob は `trials/<試行の id>/goal-grader/o1/result.json` を 1 件見つけ、`result` は `reached`。`check.txt` は `exit: 0`。kind は stub（LLM 0）。
   - `bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh`: exit 0（316 秒）、`test-real-llm-entry: OK`。(1) 6 試行を採点、(2) o1 reached（stub）と
     glob と旧い写し先なしの確認が通った、(3) lh-new の negative.py は exit 1・lh-old は exit 2、(4) patterns.py judge exit 0、(5) 4 語が 7 file に出ない。
3. ADR D4 の付記とこの file・pilot-loop.md に原因・直した所・check の結果がある
   - ADR [2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の末尾の「付記 2026-12-08（unit pilot-loop の review-fix）」。
   - この file と [pilot-loop.md](../pilot-loop.md) の結果・未解決。

## 検査（提出時の HEAD で実行）
2026-12-08T06:46Z〜06:52Z に、commit「pilot-loop review-fix: fixtures に bytecode を書かない import と goal-grader の写し先 trials/<trial>/goal-grader/<o>/」の後の
HEAD で実行した。その後の commit は ADR と進捗（docs）だけなので、文書の検査はその後の HEAD で流し直した。

| command | exit | 秒 | 要点 |
|---|---|---|---|
| `bash scripts/dev/test-affected.sh` | 0 | 225 | 対象 crate なし。long-horizon-pilot の単体試験（各 file `OK`）、`test-git-seed: OK`、`test-stub-reviewer: OK`、`test-launcher-refusals: ok (7 refusals, cargo not started)`、`repo_health_gate: all checks passed` |
| `cargo clippy --workspace -- -D warnings` | 0 | 56 | warning は vendor の deno_core の deprecated 1 件だけ（既存） |
| `cargo fmt --all -- --check` | 0 | 9 | 差分 0 |
| `sh scripts/dev/check-doc-links.sh` | 0 | 9 | `check-doc-links: ok`（最後の commit の後の HEAD） |
| `sh scripts/dev/progress-index.sh --check` | 0 | 1 | `progress-index --check: ok`（最後の commit の後の HEAD） |
| `sh scripts/dev/check-adr-numbers.sh` | 0 | 0 | `check-adr-numbers: ok (493 files)` |

repo-health は verdict pass、`worsened=1` は `dup.contract`（python の型 `UsageError` が 3 file。`pilot_budget.py` を含む）で、この WU の変更ではない。

## 未解決
- Task の受け入れ条件 4 の command（基準 `git merge-base HEAD main` の test-affected。ほぼ全 crate と web・control-ts）は、この WU では流していない
  （run の壁時計 3600 秒に収まらない）。統合（integrate-repair）と final review が流す。この WU では、落ちた試験（`long_horizon_public_contract`）を
  python の試験の後に流して通ることを確かめた。
- [stub-verify](stub-verify.md) の記録は、旧い写し先 `goal-grader/<試行の id>/o1/result.json` を書いている。その WU の時点の記録なので書き換えていない。
