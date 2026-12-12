---
title: cargo clippy --workspace --tests の指摘を直し、試験の target を clippy の検査に入れるかを人に決めてもらう
tasks: [01M9MMY3BZQET7XR9T5YVF9FQT]
status: blocked
updated: 2026-12-12
---
# cargo clippy --workspace --tests の指摘を直し、試験の target を clippy の検査に入れるかを人に決めてもらう

完了日: 未完了（試験の target を検査に入れるかの人の決定 `clippy-test-targets` を待つ）

task 01M9KX27182NFCEEGD255Q2S7H の進捗 [2026-12-12-replan-integration-repair-deps](2026-12-12-replan-integration-repair-deps.md) の
「提案」2 の実装。`cargo clippy --workspace --tests -- -D warnings` が落ちる指摘 21 件を直し、exit 0 にした。`#[allow(...)]` は
1 件も足していない。試験の target を clippy の検査（WU の check・release gate・CLAUDE.md の必須の検査）に入れるかは、worker の決定
`clippy-test-targets` で人に聞いている。人の答えが出るまで検査の入口（下の「clippy を呼んでいる場所」）は変えていない。
基準は `git merge-base HEAD main`。

## 変更（commit の件名）

- `clippy-tests fix: cargo clippy --workspace --tests -- -D warnings の 21 件の指摘を直す（#[allow] は使わない）` — 下の表の 22 file。
  試験の assert・待ち・入力と製品コードの挙動は変えていない（各行の「直し方」）。製品側の file は `dispatcher/work_units.rs` だけで、
  変えたのは `#[cfg(test)]` の型の書き方だけ。
- `clippy-tests progress: 指摘の全数・clippy の呼び出し箇所・--tests の所要時間の実測と、人への決定を進捗に書く` — この file。
- `clippy-tests fix: work_units.rs の試験用の型の別名の doc を消し、production の行を基準と同じにする` — 1 つ目の test-affected.sh が
  repo health の `size.responsibility-growth`（2037 → 2038 行）と `source-size`（2038 → 2039 行、閾値 2000）で exit 1 になった。
  `#[cfg(test)] type WriteHook` の上に置いた `///` の 1 行が production の行に数えられていた。消して両方とも基準と同じ行数に戻した。
- `clippy-tests progress: 提出時の検査の結果を書く` — この file の「証拠」節。
- `clippy-tests progress: 記入の後の検査の結果を書く` — 同じ節の、記入の後に再実行した検査の結果。

## 直す前に落ちた指摘（全数 21 件・15 の compile 単位）

command: `cargo clippy --workspace --tests --keep-going -- -D warnings`（直す前の HEAD = 基準で実行）→ exit 101。
`--keep-going` を付けないと最初に落ちた crate（task-core の lib test）で止まり、5 件しか見えない。起票時の 3 件（task-dispatch）の
ほかに 18 件あった。別 task 01M9E8CT4T25MBRKH0XPH7MZWT の「task-core の lib test に 5 件」は下の 15〜19 と一致した。

| # | 場所 | lint | 直し方 |
|---|---|---|---|
| 1 | `crates/task-api/tests/parent_checkpoint_pivot_chain.rs:416` | `double_ended_iterator_last` | `.last()` → `.next_back()`（`filter_map` の最後の要素で同じ値） |
| 2 | `crates/task-api/tests/parent_checkpoint_shadow.rs:575` | `double_ended_iterator_last` | 同上 |
| 3 | `crates/task-api/tests/parent_checkpoint_shadow.rs:773` | `needless_borrows_for_generic_args` | `to_value(&d.effective.axes)` → `to_value(d.effective.axes)`（`Axes` は `Copy`） |
| 4 | `crates/task-api/tests/parent_checkpoint_shadow.rs:979` | `needless_borrows_for_generic_args` | 同上（`rec.effective.axes`） |
| 5 | `crates/task-api/tests/parent_checkpoint_live.rs:664` | `double_ended_iterator_last` | `.last()` → `.next_back()` |
| 6 | `crates/task-worker/src/adapter.rs:561`（`settings_tests`） | `type_complexity` | 試験 module の中に `type EnvLog` を置き、`Probe::log` の型に使う |
| 7 | `crates/task-worker/src/cluster_login/tests.rs:1336` | `manual_contains` | `third.iter().any(\|a\| *a == known)` → `third.contains(&known)` |
| 8 | `crates/campaign/src/ops_r1_intake_tests.rs:336` | `type_complexity` | 試験関数の中に `type Edit = Box<dyn Fn(&mut SourceInput)>` |
| 9 | `crates/celeris/tests/cap_probe_real_daemon.rs:72` | `empty_line_after_doc_comments` | 次の関数 `tools` の doc に混ざる孤立した `///` を `//` にする（文は残す） |
| 10 | `crates/celeris/tests/ops_r1_measure.rs:38` | `empty_line_after_doc_comments` | 同上（次の `STUB` の doc に混ざっていた） |
| 11 | `crates/campaign/tests/support_cases/mod.rs`（`lock_grading`・`lock_cli`・`cap_probe`・`lock_execution` の 4 binary） | `duplicate_mod` | 4 つの試験 file の `#[path] mod support_cases;` を `use preflight_setup::support_cases;` に替え、`preflight_setup/mod.rs` の `mod support_cases` を `pub mod` にする |
| 12 | `crates/campaign/tests/long_horizon_bench.rs:222` | `explicit_counter_loop` | `let mut n`・`n += 1` を `.enumerate()` に替える（`continue` が無いので同じ値） |
| 13 | `crates/celeris/src/model_discovery/tests.rs:67` | `empty_line_after_doc_comments` | 9 と同じ（次の `ids` の doc に混ざっていた） |
| 14 | `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e.rs:1117` | `deprecated`（`time::format_description::parse`） | `parse_borrowed::<1>` に替える（time 0.3.55 の `parse` の本体が `parse_borrowed::<1>(s)`） |
| 15 | `crates/task-core/src/chat/triage_tests.rs:1038` | `cloned_ref_to_slice_refs` | `[after.clone()]` → `std::slice::from_ref(&after)` |
| 16 | `crates/task-core/src/strategy/tests/review.rs:358` | `type_complexity` | 試験関数の中に `type Edit = Box<dyn Fn(&mut Value)>` |
| 17 | `crates/task-core/src/strategy/tests.rs:356` | `type_complexity` | 同上 |
| 18 | `crates/task-core/src/strategy/tests.rs:714` | `type_complexity` | 試験関数の中に `type Edit = fn(&mut Value)` |
| 19 | `crates/task-core/src/parent_checkpoint/tests.rs:381` | `useless_vec` | `vec![…]` → `[…]`（`children.iter()` しか使わない） |
| 20 | `crates/task-dispatch/src/dispatcher/work_units.rs:21`（`#[cfg(test)]` の `run_write_hook`） | `type_complexity` | `#[cfg(test)] type WriteHook` を置き、2 つの試験用 hook の static と `run_write_hook` の引数に使う |
| 21 | `crates/task-dispatch/src/dispatcher/tests/human_gates.rs:759` | `collapsible_if` | `if nth >= 1 && let Ok(permit) = …` の let chain（edition 2024。`&&` で `nth >= 1` のときだけ待つのは同じ） |

- 11 の 4 binary は同じ 1 件の診断が binary ごとに出る（cargo は同じ文面を 1 回だけ表示する）。binary ごとに数えると 24 件。
- 11 の統一で cases root を作る `OnceLock` が binary ごとに 1 つになる。cases root は中身の sha256 で決まる dir
  （`CARGO_TARGET_TMPDIR/test-cases-<hash>`）で、2 つ目の呼び出しは既にある dir を返すので、試験が読む入力は変わらない。
- `#[allow(...)]` で黙らせた箇所: 無し。
- 直した後も残る表示: `crates/script-runtime/vendor/deno_core/uv_compat/tcp.rs:818` の `deprecated`（`TcpStream::set_linger`）の warning。
  vendor の deno_core は workspace の member でないので `-D warnings` が掛からず、exit を変えない。直す前の `cargo clippy --workspace`
  にも出ていた。範囲外なので触っていない。

## clippy を呼んでいる場所（`git grep -n "cargo clippy"`、履歴の文書 = progress・ADR・PROGRESS.md・reports を除く）

検査の入口（人が「入れる」と答えたときに変える候補）:

| 場所 | 中身 | 何が使うか |
|---|---|---|
| `.config/celeris/workspace.toml:20` | `check = [..., "cargo clippy --workspace -- -D warnings", ...]` | WU の check・review の必須の検査・配送前の照合（`docs/guides/workspace.md`） |
| `scripts/selfdeploy/release.sh:473` | `run_step cargo-clippy "$BUILD" -- cargo clippy --workspace -- -D warnings` | release gate。高 risk の path class `selfdeploy` なので、変えると設計 review の対象になる |
| `CLAUDE.md:15` | 「各Phase完了時に必ず」の `cargo clippy --workspace -- -D warnings` | 全 agent の必須規則（worker が prompt の先頭に写す） |

agent への指示・説明の文書（入口ではないが、入口を変えたら同じ変更で揃える候補）:

- `.claude/agents/auditor.md:11`（`--workspace`）、`.claude/agents/implementer.md:11`（`-p <crate>`）
- `agent-docs/GOAL_TEMPLATE.md:3`、`agent-docs/guides/progress-files.md:36`、`docs/guides/workspace.md:19`、`docs/guides/browser-capability.md:92`
- `docs/ops/selfdeploy.md:127`（release gate の段の説明）、`docs/ops/project-controller.md:231`（段の名 `cargo-clippy`）
- `crates/task-worker/src/claude_code/prompt.rs:1267`・`:1990`（worker への指示文の例）
- `README.md:179` は既に `cargo clippy --workspace --all-targets -- -D warnings` と書いている（現行の入口と食い違っている）。

入口ではないもの（触らない）: `scripts/dev/edit-activate-baseline.sh:371`・`scripts/dev/llm-improve/trial.sh:236`（計測の台本。`-p <crate>`）、
`crates/task-core/src/workspace_config.rs:195`・`crates/task-core/testdata/execution-plan/v1-basic.json:12`・`crates/task-worker/src/check_slots/tests.rs:169`
などの試験の入力、`scripts/selfdeploy/tests/release_*`（段の名の照合）。`scripts/dev/test-affected.sh` と `scripts/dev/repo-health/` は clippy を
呼ばない。入口の 3 か所はどれも repo-health の `policy_paths` に当たらない（人の差分の承認の手順は要らない）。

## --tests を足したときの所要時間（直した後の HEAD で実測）

条件: このホスト（24 core、測定中の load average 10〜64）。`CARGO_TARGET_DIR` は task の scratch、`CARGO_INCREMENTAL=0`、host の
rustc-wrapper（sccache）。依存 crate は build 済み。各測定の前に workspace の 15 member を `cargo clean -p …` で消し、member の検査を
毎回やり直す状態から測った（WU の最初の check に近い）。値は `/usr/bin/time` の wall 秒（括弧は user 秒）。

| command | 1 回目 | 2 回目 | 3 回目 | 4 回目 |
|---|---|---|---|---|
| before: `cargo clippy --workspace -- -D warnings` | 61.8（84.6） | 53.9（75.8） | 66.8（93.3） | 64.8（89.0） |
| after（置き換え）: `cargo clippy --workspace --tests -- -D warnings` | 94.0（302.4） | 92.1（290.0） | | |
| after（追加）: before の直後に続けて `--tests` | 163.9（381.1） | 104.5（310.7） | | |
| 参考: `cargo clippy --workspace --all-targets -- -D warnings`（全 member の root file を touch した後） | 150.6（382.4） | | | |

- 1 回あたり、置き換えで約 +30〜40 秒、追加（2 本続けて走らせる）で約 +100 秒（1 回は load の下で +164 秒）。user 秒は約 3.5 倍になる。
- before の直後に `--tests` を走らせても member 15 個をすべて検査し直した。2 本は workspace member の検査結果を共有しない
  （試験の build で dev-dependency の feature が足されるためと推定。未確認）。
- touch を使った増分の測定（task-dispatch の `lib.rs` を touch）は、順番によって 2 本目が検査し直したり（23 秒）、し直さなかったり
  （1〜2 秒）して揃わなかった。原因は確かめていないので判断材料にしない（生の値は run の artifacts の `logs/timing*.tsv`）。
- 直す前の `--tests` は最初に落ちた crate で止まる（`--keep-going` 無しで 54.0 秒・exit 101、`--keep-going` 付きで 68.9 秒・exit 101）。

## 増える指摘の数

- `cargo clippy --workspace -- -D warnings`（試験の target を含まない）は直す前も 0 件・exit 0。
- `--tests` を足すと、直す前は 21 件（binary ごとに数えて 24 件）増え、exit 101。直した後は 0 件・exit 0。
- `--all-targets`（`--tests` に lib・bin の通常の検査と example 9 個・bench を足したもの。workspace に bench は無い）も直した後は 0 件・exit 0。

## 人への決定（`clippy-test-targets`）

worker の決定で人に聞いている（`needed_before: self`）。選択肢:

1. 入れる（`--all-targets` に置き換え）: 入口の 3 か所の `cargo clippy --workspace -- -D warnings` を `cargo clippy --workspace --all-targets -- -D warnings`
   に替え、上の指示の文書を同じ変更で揃える。1 回 54〜67 秒が約 151 秒になる。`README.md:179` と一致する。
2. 入れる（`--tests` を足す）: 入口の 3 か所に `cargo clippy --workspace --tests -- -D warnings` を足す。1 回あたり約 +100 秒。
3. 入れない: 入口は変えない。理由（WU の check ごとの時間を増やさない）をこの file に残し、試験の指摘は今回のように別 task でまとめて直す。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `bash scripts/dev/test-affected.sh` → exit 0（1331 秒。nextest: `Summary [ 803.499s] 9121 tests run: 9121 passed (18 slow), 35 skipped`。
  web: `Tests  777 passed (777)`。test-ts-verify: `20 passed, 0 failed`。repo-health: `verdict=pass`、new=0・worsened=0）。
- `cargo clippy --workspace --tests -- -D warnings` → exit 0（受け入れ条件 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- 上の 4 つは `clippy-tests fix: work_units.rs …` の commit の後に実行した。その後の変更はこの節の記入だけで、記入の後に
  `bash scripts/dev/check-health.sh`・`sh scripts/dev/progress-index.sh --check`・`cargo fmt --all -- --check` を再実行した（下）。
- 記入の後: `bash scripts/dev/check-health.sh` → exit 0（`verdict=pass`、new=0・worsened=0）。`sh scripts/dev/progress-index.sh --check` → exit 0。
  `cargo fmt --all -- --check` → exit 0。

## 未解決

- 人の決定 `clippy-test-targets` の答え。答えが出るまで検査の入口は変えない。「入れる」なら次の run で入れ、入れた場所と差分をここに書く。
- touch を使った増分の測定が順番で揃わなかった原因（上の所要時間の節）。
- 本番への移行: 無し（今回の変更は試験と `#[cfg(test)]` のコードだけ。config・DB の書き換えは無い）。

## 提案

- 人が「入れる」を選んだら、`scripts/selfdeploy/release.sh` の段の名 `cargo-clippy` は変えずに command だけを替える
  （`scripts/selfdeploy/tests/release_*` が段の名で照合し、`docs/ops/project-controller.md` が段の名を挙げている）。
