---
tasks: [01M9Y642RJ0GZYKMEXR69Z75ZZ]
---
# 2026-12-16 `scripts/selfdeploy/tests/` の試験はすべて cargo の試験として走らせ、test-affected は `scripts/selfdeploy/` の変更でそれを選ぶ

状態: 採用（task 01M9Y642RJ0GZYKMEXR69Z75ZZ。人の決定 2026-12-16 00:59Z）

関係: [ADR 2026-10-20-full-tests-at-release-only](2026-10-20-full-tests-at-release-only.md)（全体の試験は release gate だけ、test-affected の契約 D3）、
[ADR 2026-11-10-test-target-bundles](2026-11-10-test-target-bundles.md)（test target の束ね方、cargo の呼び方 D6）、
[ADR 2026-11-12-host-check-slots](2026-11-12-host-check-slots.md)（host の検査の枠）、
[ADR 2026-12-15-promote-backup-read-snapshot](2026-12-15-promote-backup-read-snapshot.md)（この決定の起点）、
[ADR-0041](0041-self-improvement-loop-hardening.md) D4・§8（どの版の script が走るか、release gate の試験）。

## 背景

- `scripts/selfdeploy/tests/` の 35 本（fixtures を除く）のうち、自動の経路（test-affected・release gate・cargo の試験）から呼ばれるのは
  6 本だけだった。release・昇格・rollback の script を守る残りの試験は、人が手で走らせたときだけ落ちた。
- `scripts/dev/test-affected.sh` は crate の file しか見ないので、`scripts/selfdeploy/` だけの変更では何も走らせずに exit 0 になった。
- release の試験は偽の release.sh を丸ごと走らせ、その中の `test-parallel.sh` が host の検査の枠を取る。worker や gate の環境のまま
  走らせると、本物の枠を取り合い、`CELERIS_LOGS_DIR` などの本番の path を継ぐ。

## 決定

### D1. 35 本を 1 本ずつ cargo の試験にする（release.sh に段を足さない）

`crates/celeris/tests/selfdeploy_scripts.rs` が `scripts/selfdeploy/tests/` の script を 1 本 1 試験で起こす。`celerisctl` の binary が要る
`release_notes_promote.sh` だけは celerisctl の `tests/unmapped_suite/release_notes_script.rs` が起こす（cargo が試験に渡す binary は自分の
package のものだけ）。release gate の `cargo-test` の段（`test-parallel.sh` の workspace 全体の nextest）がそのまま走らせる。

同じ試験 `every_script_has_a_cargo_test` が、dir の file と起こす一覧の一致を確かめる。新しい試験の file を足して一覧に書き忘れると落ちる。

release.sh に `selfdeploy-tests` の段を足す案は採らない。
- 効く時期: gate は `current` の release.sh で走る。段を足しても、この変更を含む release の gate では走らず、次の release からになる。
  cargo の試験は、ビルドする sha の木にあるので、この変更を含む最初の release の gate から走る。rollback した後の gate でも走る。
- 再帰: release の試験は release.sh を丸ごと起こす。段を足すと、試験の中の release.sh がまた全試験を起こすので、飛ばすための切替が要る。
- 段の記録は足りる: 落ちれば `failed_step` が `cargo-test`、`cargo_test.failed` に数、`.gate-cargo-test.log` に落ちた試験の名前
  （= script の名前）が残る。秒は並列の nextest の中に入り、gate の時間は script の秒の合計だけ延びることがない。

### D2. script は隔離した環境で起こす

起こす関数は `crates/celeris/tests/support/selfdeploy_script.rs` の 1 つだけ。環境は空から始め、`PATH`・`LANG`・`LC_ALL`・`USER`・`LOGNAME` だけを
継ぎ、`HOME`・`TMPDIR`・`CELERIS_CHECK_SLOTS_DIR` は試験ごとの一時 dir にする。本番の path（`CELERIS_*`・`SD_*`）、gate の指定
（`SD_GATE_SKIP_HOST_TESTS` など）、host の検査の枠は script に届かない。出力は一時 file に書かせる（pipe にすると、script が残した孫の
process が pipe を握る間、試験が終わらない）。

### D3. 道具が無いことは合格にしない

`verify_web_app_start.sh`（sqlite3・`/usr/bin/node`）と `promote_handoff_settled.sh`（sqlite3）は、道具が無いと exit 0 で抜けていた。自動の経路では
「走らなかった」ことが見えないので、失敗にする（ADR 2026-11-21-release-gate-second-stage-skip と同じ考え）。

### D4. test-affected は `scripts/selfdeploy/` の変更で、それを読む試験の binary を選ぶ

`scripts/selfdeploy/` の file が変わったら、`crates/*/tests/` の `.rs` のうち path `scripts/selfdeploy` を書いているものを `git grep` で探し、
その file を含む試験の binary を nextest の `binary_id(=…)` で対象に足す。binary は `cargo metadata` の target から決める（target の file はその binary、
束の `main.rs` と同じ dir の file はその束、`tests/support/` などの支援 file はその file 名を書く試験 file の binary、それも無ければその package の
全試験 binary）。1 つも見つからなければ失敗にする。
`--list` は `selfdeploy: <binary id …> (理由: scripts/selfdeploy/ の変更。それを起こす・読む試験の binary)` の行を出す。

- crate（celeris）全体を足す案は採らない。script の変更は crate の code を変えないので、script を読まない試験（celeris だけで約 1000 件）を
  走らせても検出は増えない。一方、`install-units.sh` を起こす試験は celeris-credentiald にあり、celeris を足すだけでは漏れる。
  crate として celeris-credentiald も足すと逆依存の閉包でほぼ全 crate になる。
- 変えた `tests/*.sh` だけを直接走らせる案も採らない。`promote.sh` や `lib.sh` の変更がどの試験に効くかを script の側に書き写すことになり、
  起こし方（環境の隔離）も 2 つになる。
- 選ぶ一覧を test-affected.sh に書かず探すのは、`control-ts/fixtures/` を読む crate の選び方と同じ。新しい試験を足したときに漏れない。

`scripts/dev/test-affected.sh` とその選び方の試験 `scripts/dev/tests/test-affected-list.sh` の変更では、この試験を走らせる。今まで、この試験を
呼ぶ自動の経路は無かった。

### D5. 消すもの

- `crates/celeris/tests/cos_delivery_suite/{deployment_audit,deployment_backup}.rs` と `crates/celeris/tests/cos_skill_sync.rs`。起こしていた
  6 本は `selfdeploy_scripts.rs` が起こす。
- `scripts/selfdeploy/tests/browser_ledger_credential_evidence.sh`。中身は `browser_ledger_release_stages.sh` の `exec` だけで、同じ試験を 2 回
  走らせることになる。検出は変わらない。

## 守る不変条件と試験

- `scripts/selfdeploy/tests/` のどの試験も、自動の経路から漏れない: `every_script_has_a_cargo_test`。
- script が落ちたら cargo の試験が落ちる・script の環境に親の環境が入らない: 同じ file の `a_failing_script_fails_its_test`・
  `scripts_run_in_an_isolated_environment`。
- cargo の試験が落ちたら gate が `cargo-test` で落ち、release を作らず、gate.json と log に残る: `scripts/selfdeploy/tests/release_parallel_test_gate.sh`。
- `scripts/selfdeploy/` だけの変更で該当の試験を選び、文書だけの変更では選ばない: `scripts/dev/tests/test-affected-list.sh` の (h)。
- `unpromoted-release-no-takeover` に触れない。release.sh・promote.sh・rollback.sh・lib.sh は変えない。
