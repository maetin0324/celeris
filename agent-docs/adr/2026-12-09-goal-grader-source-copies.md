---
tasks: [01M985CY47M9DDTT43VJNZPJYG]
---
# ADR 2026-12-09: goal-grader の束の出典の写し — 試行の raw から判定を検査し直す

- 日付: 2026-12-09
- 状態: Accepted
- 関係: real-llm-loop（task 01M985CY47M9DDTT43VJNZPJYG）の WU src-store-read。親 ADR
  [2026-12-07-goal-loop-real-llm-loop](2026-12-07-goal-loop-real-llm-loop.md) の D4（raw の写し先）・D6（case (b) の取り直し）と
  付記 2026-12-08（unit lh-verdict）の「未解決」を解く。親 ADR は子 pivot-rule も付記を足すので、この判断は別の ADR に書く。
- 変えない契約: [ADR 2026-12-05-goal-loop-eval-harness](2026-12-05-goal-loop-eval-harness.md) D5 の束・判定の形と `check-verdict` の
  判定・合格線、D3 の Goal の終端の規則と `reached_reason` の 1〜7 段の順（付記 2026-12-06 (1)）、daemon の goal_grader の呼び方。
- 写しを作る側: driver の `copy_goal_grader`（WU grader-src-copy）。この ADR は置き場と読みの規則を決め、読む側（`grader_input.py`・
  `negative.py`）を直す。

## 背景

実 LLM の 1 回目の pilot の束（final review の reviewer run が書く）は、出典に次を引く。

- `code`: 試行の repo（`repo: "trial-repo"`）の commit の blob（例 `b1a883b3…:out/o1.txt`）。
- `raw`: 試行の一時 dir の絶対 path（例 `/tmp/long-horizon-pilot.xm87ZP/C06-new-s1/ws/<root>/artifacts/goal-grader/o1/check.log`）。

daemon の goal_grader は final review の時点で `check-verdict --root <作業ツリー>` を流すので、そのときは読める。driver が `--out` に写す
`trials/<trial>/repo` は `.git` を持たず、`/tmp` の dir は試行の後に消える。取り込んだ raw の `negative.py run --lh-raw` は、
`grader_input.content_of` がこの repo の git と手元の path しか読まないため、出典が `file_missing` になり、new の 6 試行が全て
`verdict_rejected`（5 段）になった（unit real-eval の plan_issue の原因 (2)）。

## 決定

### D1 写しの置き場

- 試行の `trials/<trial>/goal-grader/<o>/sources/<source id>`。`<o>/` は親 ADR 付記 2026-12-08 review-fix の写し先（`bundle.json`・
  `verdict.json`・`result.json`・`check.txt` と同じ dir）。
- 束の出典のうち `artifact`・`code`・`raw` の 1 件ごとに 1 file。file 名は出典の `id` そのまま。中身はその出典の bytes で、`code` は
  `<commit>:<path>` の blob、`artifact`・`raw` は `path` の file。`task`・`decision` は中身を持たないので写さない。
- 写すのは driver で、試行の終わり（試行の repo と一時 dir が残っているうち）に写す（WU grader-src-copy）。

### D2 読みの規則（`grader_input.py`）

- `content_of`（出典の bytes の読み。owner）は写しの dir（copies）を受ける。copies を渡したとき、`artifact`・`code`・`raw` の bytes は
  `copies/<id>` だけから読む。`--root` の file・git には戻らない。
- 写しの無い出典は今と同じ `file_missing`。`copies/<id>` を解いた path が copies の外にある（id の `..`、外を指す symlink）ときも読まず
  `file_missing` にする。写しの sha256 が束の宣言と違えば今と同じ `sha256_mismatch`。どちらも違反なので、読めない出典を合格にしない。
- 位置（locator）の行数は写しの bytes で数える。`locator` の path の接頭辞は束の `path` と照らす（今と同じ。写しの file 名とは照らさない）。
- `check_verdict` の他の判定（判定の欄、grader、出典の無い項目、reached の根拠の kind、自己採点）と合格線は変えない。
- CLI は `check-bundle`・`check-verdict` に `--sources <dir>` を足す。渡さなければ今と同じ（`--root` の file と git）。daemon の goal_grader は
  渡さない（final review の時点では出典が作業ツリーと一時 dir にある）。

### D3 `negative.py` の読み

- `reached_reason` は、`verdict_ref` の file の隣（同じ dir）の `sources/` が dir なら、それを copies として `check_verdict` に渡す。
  dir が無ければ今と同じ（root は repo の根）。1〜7 段の順と理由の名は変えない（写しが欠けた・違う束は 5 段 `verdict_rejected`）。
- trace（eval-harness D2）の形は変えない。`judge` は trace だけから `reached_reason` を見直すので、写しの置き場を判定の file からの
  相対の決まり（D1）にし、trace に欄を足さない。
- 既存の raw（既定の `a9/llm`、fixture `lh-verdict`、`examples/`）は `sources/` を持たないので、読みは変わらない。

### D4 commit の照合の扱い

- 写しから読むとき、`code` の出典の commit が実在するか、その commit の `path` の blob が写しと同じかは確かめない（試行の `.git` は
  raw に無い）。確かめるのは commit の形（40 桁の 16 進）と、写しの sha256 が束の宣言と一致することだけ。
- 束の宣言は束の sha256 で固定される。`negative.py` は束を `result.json` の `bundle_sha256`（daemon の goal_grader が final review で受けた束）で
  `origin.sources` に入れ、4 段で照らす。daemon はその束を final review の時点に `--root` の作業ツリーで `check-verdict` に通し、そのときに
  commit の blob の sha256 を確かめた。よって写しの sha256 が宣言と一致すれば、写しは review の時点に検査された bytes と同じ。
- commit の実在の記録は raw の `result.json`（`check_exit`・`result`）と driver の `check.txt`（試行の終わりに試行の repo を `--root` にした
  `check-verdict` の出力）にある。`reached_reason` はこれらを読まない（D3 の段を変えない）。

## 守る不変条件

- 読めない出典を合格にしない: copies を渡したときに写しが無い・copies の外を指す出典は `file_missing`、bytes の違う写しは `sha256_mismatch`。
- 正本は 1 つ: copies を渡したら証拠の bytes は写しだけから読み、`--root` に戻らない（どちらから読んだかが入力で決まる）。
- copies を渡さない `check-bundle`・`check-verdict`（daemon の goal_grader を含む）は今と同じ結果を返す。
- 試験: `scripts/dev/goal-loop-eval/test_grader_input.py` の `SourceCopies` と `test_negative.py` の `LongHorizonSourceCopies`（fixture
  `scripts/dev/goal-loop-eval/fixtures/lh-sources/`）。写しがそろえば `reached_with_verdict`、raw の写しが 1 件無い・写しの 1 byte が違えば
  `verdict_rejected`。既存の `fixtures/lh-verdict` の試験は変えずに通る。

## 却下した案

- 写しが無ければ `--root` に戻る: 承認の無い fallback で、同じ出典の bytes の出どころが 2 つになる。どちらで通ったかが raw から分からない。
- trace の `verdict_ref` に写しの dir の欄を足す: eval-harness D2 の trace の形が変わり、`holdout.py`・`examples/` の trace にも波及する。
  置き場が判定の file の隣に決まっていれば要らない。
- `trials/<trial>/repo` に `.git` を写す: raw が大きくなり、`/tmp` の `raw` の出典は救えない。
- 束の `path` を写しに書き換える: 束の sha256 が `result.json` の値と合わなくなり 4 段で落ちる。review の時点の束と別物になる。

## 影響

- `scripts/dev/goal-loop-eval/grader_input.py`（`content_of`・`source_problems`・`check_bundle`・`check_verdict` の copies、CLI の `--sources`）。
- `scripts/dev/goal-loop-eval/negative.py`（`reached_reason` が判定の隣の `sources/` を渡す）。
- 写しが無い今の 1 回目の pilot の raw は、取り直しても `verdict_rejected` のまま。写しを作るのは driver（WU grader-src-copy）と、取り込みの
  手順（WU real-eval-b）。
