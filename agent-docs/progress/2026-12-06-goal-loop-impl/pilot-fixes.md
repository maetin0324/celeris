---
title: goal-loop 8 pilot-fixes（子 2 の未解決 (d) test-git-seed.sh の exit 1 と (e) test-affected の long-horizon-pilot の一覧）
tasks: [01M94RJWH9PB5WQJCKZ2NXWCDQ]
status: done
updated: 2026-12-06
---
# goal-loop 8 pilot-fixes（WorkUnit pilot-fixes）

完了日: 2026-12-06

## 結論
- (d) `scripts/dev/long-horizon-pilot/test-git-seed.sh` は exit 0 になった。原因は試験の側で、stub の契約が 2026-11-05 に変わった後も
  旧い契約（台本の答え `--answers`）で stub を呼んでいた。試験を今の契約（公開の repo-seed と、acceptance が名指す
  `python3 minichunk.py verify <case> <id>`）に合わせた。検査は弱めず、1 つ足した（`out/o1.txt` が `status: verified`）。
- (e) `scripts/dev/test-affected.sh` の long-horizon-pilot の節に `test_pilot_daemon.py` と `parent-eval-blind/test_driver.py` を足した。
  同じ節で `test-git-seed.sh` も走らせる（(d) が 1 か月気づかれなかったのは、どの自動の一覧にも入っていなかったため）。
  節の起動の条件に `scripts/dev/parent-eval-blind/` を足した（対照 pilot の driver も `pilot_daemon.py` を使う）。
- (b) 行の無い案件の見送りが warn だけの件は、code を変えずに残した。理由と担当の案は下の「(b) を残す理由」。

## (d) の原因
- `stub_harness.py` は commit「p0c: long-horizon bench v2 — 公開の契約と保護領域の検査 script で採点し、hash の oracle を消す」（2026-11-05）で
  `--answers`（台本の答えを `out/<id>.txt` に書く経路）を消し、acceptance の文が名指す公開の手順
  `` `python3 minichunk.py verify <case> <id>` `` を作業 tree で実行したときだけ `out/<id>.txt` を作って commit するようになった。
- `test-git-seed.sh`（commit「pilot-git: pilot の作業場所を git にし stub が成果を commit する」、2026-11-05）はその後も
  `README.md` だけの seed と、手順を含まない acceptance（`c-o1: x`）と `--answers` で stub を呼んでいた。stub は手順の無い Outcome を
  飛ばすので何も書かず、commit も無く、検査 `out/o1.txt is not on main` で exit 1 になっていた。
- driver の `make_git_seed` は正しく動いていた（branch main・`README.md` の追跡の検査は通っていた）。owner は試験の script 自身で、
  `stub_harness.py` と `driver.py` は変えていない。

## (e) の原因
- 子 2 の WorkUnit driver-dedupe は `pilot_daemon.py` と `test_pilot_daemon.py` を新しく作り、2 つの driver の試験に `DaemonDelegation` を足したが、
  `test-affected.sh` を変えると test-affected 自身が ts-verify と 6 crate の nextest を走らせるため、一覧への追加を見送って提案に残した
  （`agent-docs/progress/2026-12-05-goal-loop-repair/driver-dedupe.md` の「提案」）。owner は `test-affected.sh` の long-horizon-pilot の節。

## 変えた file
| file | 変更 |
|---|---|
| `scripts/dev/long-horizon-pilot/test-git-seed.sh` | seed を `tests/fixtures/long-horizon/public/C01/repo-seed`（driver が使う公開の seed）にし、acceptance に `` `python3 minichunk.py verify C01 o1` `` を書く。`--answers` を消す（stub に無い引数）。`minichunk.py` の追跡と `out/o1.txt` の `status: verified` の検査を足す |
| `scripts/dev/test-affected.sh` | long-horizon-pilot の節の起動の条件を `^scripts/dev/(long-horizon-pilot\|parent-eval-blind)/` にし、`test_pilot_daemon.py`・`parent-eval-blind/test_driver.py`・`test-git-seed.sh` を走らせる |

## 守る不変条件と、既存の試験で検出できなかった理由
- stub は公開の手順だけで成果を作り、作業 tree の branch（main）に commit し、tree を汚さない。旧い試験は手順を渡さないので、
  この経路を一度も通らずに落ちていた（何も守っていなかった）。
- `pilot_daemon.py` を変えたときに、helper の試験と、helper を使う 2 つの driver の試験が自動で走る。今までは手で走らせるしかなかった。

## 命令と結果（提出時の HEAD で実行）
- 直す前: `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` → exit 1（`FAIL: out/o1.txt is not on main`）。
- 直した後: `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` → exit 0（`test-git-seed: OK`）。`bash` でも exit 0。
- 変異の確認: 写しの `stub_harness.py` の `commit_outcomes` を commit せずに返すようにして写しの試験を走らせる → exit 1
  （`FAIL: out/o1.txt is not on main`）。試験は commit の抜けを検出する。
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/<t>`（t = `test_driver_usage.py`・`test_pilot_gate.py`・
  `test_pilot_effect.py`・`test_pilot_daemon.py`）→ 全て exit 0（`OK`）。
- `python3 -I -W ignore::ResourceWarning scripts/dev/parent-eval-blind/test_driver.py` → exit 0（`OK`）。
- `bash scripts/dev/test-affected.sh --list` → exit 0（celeris・celeris-campaign・celeris-script・celerisctl・llm-proxy・task-dispatch と
  `ts-verify: test-ts-verify`。`test-affected.sh` 自身の変更が引き金）。
- `bash scripts/dev/test-affected.sh` → exit 0（1002 秒。long-horizon-pilot の 5 試験 OK と `test-git-seed: OK`、`test-ts-verify: 20 passed`、
  `4142 tests run: 4142 passed, 11 skipped`、`script bundle SKIP: 0 件`）。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace -- -D warnings` は Rust の変更が無く、run の壁時計の残りが無いため実行していない。

## (b) を残す理由
- 事項: 行の無い案件（projects の行が無い project_id）を指す task の見送りは `crates/task-dispatch/src/prompt_ancestors.rs` の
  `tracing::warn!`（"the task's project row is not in the store; …"）だけで、TickReport・event に出ない。行の無い task が残ると毎 tick warn が出る。
- 範囲の外とする理由: v3 の本実装の範囲 7 項目（到達の条件・grader の判定の検証・未達の次の行動・答えの後・grader の無い Outcome・
  到達の記録・E2E）のどれにも入らない。E2E（項目 7）の案件は行を持つので、この経路を通らない。見送りを event にするなら event の種類を
  足すことになり、高 risk の path class `events` の設計 review と ADR が要る。この WorkUnit の目的は試験の道具の修復で、その判断を含まない。
- 担当の案: 親 01M9297Q5X48W0KRTP7Q02MFMS の取りまとめ（CoS）が小さい task で起票する。owner は `prompt_ancestors.rs` の見送りの判定で、
  見送りを TickReport に数え、同じ task の見送りを 1 回だけ記録する形（毎 tick の warn をやめる）を案とする。
- 再開の条件: 本番の log にこの warn が出たとき、または親の手順 4（画面で blocked の理由を辿れる）で見送りを人に見せる必要が出たとき。

## 未解決
- `scripts/dev/long-horizon-pilot/` の `test-pilot-drain.sh`・`test-stub-reviewer.sh`・`test_pilot_drain.py` と、
  `scripts/dev/parent-eval-blind/` の `test_pilot_compare.py`・`test_pilot_score.py`・`test_research.py` は test-affected の一覧に無い。
  この WorkUnit の目的（(e) の 2 つの driver の試験）の外で、通るかは確かめていない。
