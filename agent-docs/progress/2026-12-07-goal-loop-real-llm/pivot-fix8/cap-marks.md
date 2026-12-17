---
title: pivot-fix8 cap-marks — pilot_end の印を Rust の文の正本に結ぶ試験
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-17
updated: 2026-12-17
---
# pivot-fix8 cap-marks（WU、付記 pivot-fix8 D5 の op `open_waits_at_end` の `last_returned`）

結論: `scripts/dev/long-horizon-pilot/test_driver_standin.py` に試験 `test_open_waits_at_end_marks_match_rust_sources`（class
`RustSourceMarks`）を足した。試験は Rust の file から関数の本文と const の文字列を切り出し、`pilot_end.last_returned` が読む印が
daemon の出す文と同じであることを確かめる。今の印は全て正本と一致していたので、`pilot_end.py` は変えていない。印を 1 文字変えた
7 通り（`pilot_end.py` の印 4 つ、`driver.py` の `RETURNED_MARK`、Rust の文 2 つ）で新しい試験が落ちる（exit 1）ことを確かめ、
全て元に戻した。`driver.py`・C11 の fixtures・`pilot_gate.py`・`check_outcome.py`・`test_driver_usage.py` は変えていない。
実 LLM の run は起こしていない。本番には触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief

1. 根本原因: `pilot_end.py` の印（`CAP_MARK`・`CAP_REASON_SEP`・`CAP_REASON_END`・`REASON_SEP`）と `driver.py` の `RETURNED_MARK` は
   Rust の文（`task_dispatch::execution_scheduler::returned_cap_question`、`task_core::decision::RETURNED_PREFIX` と
   `returned_outcome`）を手で写した文字列で、両者を結ぶ試験が無かった。既存の (9) の試験も手で写した文（`CAP_Q`・`RETURNED`）を
   使うので、Rust の文が変わっても落ちず、`last_returned` が理由を null にするか run を見落としても raw でしか気づけない。
2. 責務 owner: 印の正本は Rust の 2 つの file。Python の側の印の owner は `pilot_end.py`（`RETURNED_MARK` は `driver.py`）。試験の
   owner は op `open_waits_at_end` の試験の file `test_driver_standin.py`。
3. 既存の再利用先: 同じ file の `driver`・`driver.pilot_end` の import と `HERE.parents[2]`（repo の根。(4) の試験と同じ形）。
4. 選択肢: (a) Rust の file を `read_text` で読み、関数の本文（行頭の `fn` から行頭の `}` まで、rustfmt の形）の `format!` の
   リテラルと `pub const RETURNED_PREFIX` のリテラルに印を探す — 採用（LLM 0、build 不要）。(b) file 全体への部分一致 — 別の関数・
   comment の同じ語で通ってしまうので採らない。(c) Rust の側に Python の印を読む試験を置く — 印の owner は Python の側で、
   `cargo` の試験を足すと範囲（この WU は Python の試験と記録だけ）を越える。
5. 新しい状態・分岐・fallback・port: 無し（試験の helper `rust_fn_body`・`rust_format_literal` だけ）。
6. 撤去対象: 無し（手で写した `CAP_Q`・`RETURNED` は (9) の試験の入力として残す。新しい試験はそれらを正本に結ぶ）。
7. 不変条件と試験: `pilot_end.last_returned` が読む印が daemon の出す文と同じ。具体的には
   - `returned_cap_question` の format の文が `CAP_MARK` を含み、`CAP_MARK` は `CAP_REASON_SEP` より前にあり、理由の placeholder が
     `CAP_REASON_SEP` と `CAP_REASON_END` のちょうど間にあり、`RETURNED_MARK` を含まない（含めば `last_returned` は `REASON_SEP` の
     側で読む）。
   - `RETURNED_PREFIX` が `RETURNED_MARK` を含み、`REASON_SEP` を含まない（`last_returned` は印の後の最初の `REASON_SEP` で切る）。
   - `returned_outcome` は `returned_text` を呼び、`returned_text` の format の文は `{RETURNED_PREFIX}` ＋ `REASON_SEP` ＋ 理由の
     placeholder だけ。

   試験: `test_open_waits_at_end_marks_match_rust_sources`。file の docstring に不変条件 (10) と、既存の試験で検出できない理由を書いた。

## 証拠（提出時の HEAD で実行）

- `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -k test_open_waits_at_end_marks_match_rust_sources -v` → exit 0（1 件 OK）
- `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py` → exit 0（40 件 OK）
- `git diff --exit-code "$CELERIS_WU_BASE" -- scripts/dev/long-horizon-pilot/driver.py scripts/dev/long-horizon-pilot/pilot_end.py scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/long-horizon-pilot/test_driver_usage.py tests/fixtures/long-horizon/` → exit 0（差分なし）
- `sh "$CELERIS_WU_SCOPE_PATHS"` → 変えた path は `scripts/dev/long-horizon-pilot/test_driver_standin.py` とこの記録だけ
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/progress-index.sh --check` → exit 0

### 印を 1 文字変えたときの新しい試験（手で確かめ、全て元に戻した）

台本は run の `$TMPDIR` に置いた（残していない）。各書き換えの後に
`python3 -I -B scripts/dev/long-horizon-pilot/test_driver_standin.py -k test_open_waits_at_end_marks_match_rust_sources` を流し、
file を元の bytes に戻した。終わった後の `git status --short` は試験の file だけ。

| 書き換えた所 | 変更 | exit | 落ちた検査 |
|---|---|---|---|
| `pilot_end.py` `CAP_MARK` | `retry の上限` → `retry の上界` | 1 | `CAP_MARK` が format の文に無い |
| `pilot_end.py` `CAP_REASON_SEP` | `返した理由: ` → `返した理由; ` | 1 | 理由の placeholder の前後の regex が合わない |
| `pilot_end.py` `CAP_REASON_END` | `。書き手は出す前に` → `、書き手は出す前に` | 1 | 同上 |
| `pilot_end.py` `REASON_SEP` | `。理由: ` → `。理由; ` | 1 | `returned_text` の format の regex が合わない |
| `driver.py` `RETURNED_MARK` | `返しました` → `戻しました` | 1 | `RETURNED_MARK` が `RETURNED_PREFIX` に無い |
| `execution_scheduler.rs` `returned_cap_question` | `{}。書き手は出す前に` → `{}、書き手は出す前に` | 1 | 理由の placeholder の前後の regex が合わない |
| `decision.rs` `returned_text` | `{RETURNED_PREFIX}。理由: ` → `{RETURNED_PREFIX}、理由: ` | 1 | `returned_text` の format の regex が合わない |

注意: 最初の取り方（`-B` なし）では、同じ秒に同じ byte 数で書き戻した `pilot_end.py`・`driver.py` の古い `__pycache__` の pyc が
次の書き換えでも使われ、2 件目以降の失敗の理由が 1 件目の印になった。`__pycache__`（git の無視の対象）を消し、`-B` で取り直した
結果が上の表。

## commit

- `pivot-fix8 cap-marks: pilot_end の印を Rust の文の正本に結ぶ試験を足す`
- `pivot-fix8 cap-marks: 記録に test-affected が standin の試験を流さないことを書く`

## 未解決事項

- `test_driver_standin.py` は `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の一覧（`test_driver_usage.py` ほか 6 件）に
  無く、`scripts/` の下の他の台本からも呼ばれていない（`grep -rln test_driver_standin scripts/` で本人以外 0 件。提出時の HEAD で確認）。
  新しい試験も、WU・task の check で名指しで流さない限り走らない。この WU の範囲（試験の file と記録）の外なので直していない。

## 提案

- `scripts/dev/test-affected.sh` の `for t in test_driver_usage.py …` の一覧に `test_driver_standin.py` を足す（約 20〜45 秒）。
  pilot の driver・`pilot_end.py` の変更で (1)〜(10) の試験が走るようになり、Rust の文の変更（`execution_scheduler.rs`・
  `decision.rs`）でも走らせるなら、同じ台本の条件に 2 つの path を足す。
