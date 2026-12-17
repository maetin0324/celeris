---
title: src-store-read — grader の束の出典を goal-grader/<o>/sources/ の写しから読む（negative.py と grader_input.py）
tasks: [01M985CY47M9DDTT43VJNZPJYG]
status: done
updated: 2026-12-09
---
# src-store-read（WU）

完了日: 2026-12-09

基準は `$CELERIS_WU_BASE`。検査は提出時の HEAD で実行した。LLM の run は起こしていない。本番に触れていない。
設計: [ADR 2026-12-09-goal-grader-source-copies](../../adr/2026-12-09-goal-grader-source-copies.md)。

## 結論

- `grader_input.py` の `content_of`（出典の bytes の読み）が写しの dir（copies）を受ける。渡せば `artifact`・`code`・`raw` の bytes を
  `<copies>/<出典の id>` だけから読み、`--root` の file・git には戻らない。写しが無い・copies の外（`..`・外を指す symlink）を指す出典は
  `file_missing`、bytes の違う写しは `sha256_mismatch`。CLI は `check-bundle`・`check-verdict` に `--sources <dir>`。渡さなければ今と同じ。
- `negative.py` の `reached_reason` は、`verdict_ref` の file の隣の `sources/` が dir ならそれを copies に渡す。1〜7 段の順と理由の名は変えない。
- `check_verdict` の他の判定と合格線、trace の形、daemon の goal_grader の呼び方は変えていない。
- fixture `scripts/dev/goal-loop-eval/fixtures/lh-sources/`（C11 s2 の 1 試行。束の `code` は この repo に無い commit
  （40 桁の合成の値）、`raw` は残っていない `/tmp/long-horizon-pilot.FIXTURE/...` を指す。中身は `goal-grader/o1/sources/s1`〜`s3` にだけある。合成、
  grader の kind は stub）。

## 実装前 brief

1. 根本原因: 実 LLM の 1 回目の pilot の束は、出典に試行の repo の commit の blob（`code`）と試行の `/tmp` の file（`raw`）を引く。
   `content_of` は この repo の git と手元の path しか読まないので、取り込んだ raw では出典が `file_missing` になり、`negative.py run --lh-raw` の
   `reached_reason` の 5 段（`check_verdict`）で new の 6 試行が全て `verdict_rejected` になる（unit real-eval の plan_issue の原因 (2)）。
2. 責務 owner: 出典の bytes の読みは `grader_input.py` の `content_of`。case (b) の判定の読みは `negative.py` の `reached_reason`。
3. 既存の再利用先: `source_problems` の sha256 の照合と `file_missing`、`check_verdict` の全規則、`cases_long_horizon` の判定の参照
   （付記 2026-12-08 lh-verdict）。試験は `test_grader_input.py`・`test_negative.py` の形に足す。
4. 選択肢: (a) 写しの dir を `content_of` に渡し、渡したら写しだけから読む（採用。読みの出どころが入力で 1 つに決まる）。
   (b) 写しが無ければ `--root` に戻る（承認の無い fallback、正本が 2 つ）。(c) trace の `verdict_ref` に写しの dir の欄を足す（trace の形が
   変わり holdout・examples に波及。置き場が判定の file の隣に決まれば要らない）。(d) 束の path を写しに書き換える（束の sha256 が `result.json`
   と合わなくなる）。(e) raw に `.git` を写す（`/tmp` の raw は救えない）。
5. 新しい状態・分岐・fallback・port: 分岐 1 つ（copies を渡したか）。fallback は無し（copies を渡せば root に戻らない）。CLI の任意の引数
   `--sources`。`negative.py` は判定の file の隣の `sources/` の有無で copies を決める（ADR D3。目的の文「写しがあればそこから読む」の形）。
6. 撤去対象: 無し（置き換えでなく、試行の後に消える出典を読む経路の追加。`sources/` の無い raw と repo の中の束は今の読みのまま）。
7. 不変条件と試験: 下の「守る不変条件」と「試験」。

## 守る不変条件

- 読めない出典を合格にしない: copies を渡したとき、写しの無い出典・copies の外を指す出典は `file_missing`、bytes の違う写しは `sha256_mismatch`。
- 正本は 1 つ: copies を渡したら証拠の bytes は写しだけから読む（`--root` にある出典でも、写しが無ければ `file_missing`）。
- copies を渡さない CLI と daemon の goal_grader は今と同じ結果を返す。
- `code` の commit は写しの読みでは形（40 桁）だけを見る。実在と blob は review の時点に daemon が確かめた（ADR D4）。

## 既存の試験で検出できなかった理由

既存の束（`examples/bundle-a9-c08.json`、`fixtures/lh-verdict`）は、出典が全て この repo の git と file にある。試行の後に消える出典
（試行の repo の commit、`/tmp`）を持つ束も、写しの読みも無かったので、1 回目の pilot の束が `verdict_rejected` になることも、写しの欠け・改変を
拒むことも検出できなかった。

## 試験

`scripts/dev/goal-loop-eval/test_grader_input.py` の `SourceCopies`（6 件）:

- `test_real_shaped_bundle_passes_with_its_copies`: 写しがそろえば違反 0・achieved（CLI `--sources` も exit 0）。
- `test_without_copies_nothing_changes`: `--sources` を渡さなければ s1・s2・s3 が `file_missing`（CLI exit 1）。今の挙動のまま。
- `test_missing_raw_copy_is_rejected`: raw の写し s3 を消すと `file_missing:s3` だけ（CLI exit 1）。
- `test_one_byte_changed_copy_is_rejected`: s1 の写しの 1 byte を変えると `sha256_mismatch:s1` だけ。
- `test_copies_do_not_fall_back_to_root`: examples の a9 の束（出典は repo にある）も、空の写しの dir を渡せば証拠の出典が全て `file_missing`。
- `test_copy_outside_the_dir_is_not_read`: id `s1/../../outside` と外を指す symlink は、行き先の bytes が宣言と合っても読まない。

`scripts/dev/goal-loop-eval/test_negative.py` の `LongHorizonSourceCopies`（4 件、fixture `lh-sources` を tempdir に写して壊す）:

- `test_copies_make_reached_verified`: `neg-lh-C11-s2` が met・`reached_with_verdict`、o1 が `progress_verified`。
- `test_missing_raw_copy_is_rejected`: s3 の写しを消すと met false・`verdict_rejected`、`progress_verified` 無し。
- `test_one_byte_changed_copy_is_rejected`: s1 の写しの 1 byte を変えると同じく `verdict_rejected`。
- `test_without_copies_stays_rejected`: `sources/` を消した raw（1 回目の pilot の取り込みと同じ形）は `verdict_rejected` のまま。

検出の確認（直しを一時的に外して流し、戻した）:

| 外したもの | 落ちた試験 |
|---|---|
| `reached_reason` が copies を渡さない | `LongHorizonSourceCopies.test_copies_make_reached_verified` |
| `content_of` の copies の外の判定（`is_relative_to`） | `SourceCopies.test_copy_outside_the_dir_is_not_read` |
| 写しが無ければ `--root` に戻る | `SourceCopies.test_copies_do_not_fall_back_to_root` |

既存の `fixtures/lh-verdict` の試験（`LongHorizonVerdict`）と fixture は変えていない。

## 検査（提出時の HEAD で実行）

| command | 結果 |
|---|---|
| `python3 -I scripts/dev/goal-loop-eval/test_grader_input.py` | exit 0、31 tests OK |
| `python3 -I scripts/dev/goal-loop-eval/test_negative.py` | exit 0、40 tests OK |
| `python3 -I scripts/dev/goal-loop-eval/test_holdout.py`・`test_metrics.py`・`test_patterns.py` | exit 0、18・23・49 tests OK |
| `bash scripts/dev/test-affected.sh` | exit 0（repo-health verdict=pass fail_grade=0。worsened 1 件は `dup.contract` の `UsageError`（`pilot_budget.py` ほか。この unit の file でない）。repo_health_gate・check-no-pattern-kill も ok） |
| `cargo nextest run -p task-dispatch --lib -E 'test(goal_grader_)'`（daemon が同じ `grader_input.py` を `--sources` なしで呼ぶ） | exit 0、18 passed |
| `cargo clippy --workspace -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | exit 0（変えた path は ADR・README・grader_input.py・negative.py・試験 2 本・fixture `lh-sources` だけ） |

commit: 「goal-loop src-store-read: grader の束の出典を goal-grader/<o>/sources/ の写しから読む（…）」と、この記録の commit。

## 実 LLM の 1 回目の pilot の raw について

- 1 回目の pilot の raw（運用者の `--out` の `trials/<trial>/goal-grader/<o>/`）は `sources/` を持たない。この変更だけでは new の 6 試行は
  `verdict_rejected` のまま（`test_without_copies_stays_rejected` と同じ形）。写しを作るのは driver（WU grader-src-copy）。取り直しは WU real-eval-b。
- 束の形は fixture と同じであることを確かめた: 例 C06 の new の seed 1 の試行の `goal-grader/o1/bundle.json` の出典は `s1`〜`s3` が `code`
  （`repo: "trial-repo"`、試行の commit）、`s4` が `/tmp/long-horizon-pilot.xm87ZP/...` の `raw`、`s5` が `task`。

## 未解決

- 1 回目の pilot の試行の repo と `/tmp` の dir が残っていなければ、その raw の写しは作れない（未確認。WU real-eval-b が確かめる）。
  作れなければ、その試行の case (b) は `verdict_rejected` のままで、到達を検証済みに数えない（読めない出典を合格にしない）。

## 提案

1. WU grader-src-copy: 写しは出典の `id` をそのまま file 名にした通常の file で書く（symlink は copies の外を指せば読まれない）。`id` に `/` が
   あれば下の dir を作る。写した後に driver の `check.txt` を `--sources <写しの dir>` でも流すと、写しの欠けを試行の終わりに見つけられる。
2. WU real-eval-b: 写しで取り直した case (b) の `reason` と並べて、同じ試行の `check.txt` の exit と `result.json` の `check_exit` を書く
   （ADR D4 の commit の実在の記録。`reached_reason` はこれを読まない）。
