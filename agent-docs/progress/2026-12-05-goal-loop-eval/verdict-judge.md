---
title: "goal-loop 3 verdict-judge: negative.py の judge が判定の JSON を check_verdict に通し、未達の判定の達成を met false にする"
tasks: [01M9297Q6M1VDC601S2WPFB1CV]
status: done
updated: 2026-12-06
completed: 2026-12-06
---
# goal-loop 3 verdict-judge: 負の試験の judge が判定の中身を読む

完了日: 2026-12-06

親 01M9297Q5X48W0KRTP7Q02MFMS の子 3 01M9297Q6M1VDC601S2WPFB1CV の差し戻しの修正（段 fix の WU）。基準は `$CELERIS_WU_BASE`。
ADR 2026-12-05-goal-loop-eval-harness の付記 2026-12-06 の (1)(2) を `negative.py` に実装した。プロダクトのコードは変えていない。LLM 0（0 USD）。holdout v1 の tar は開いていない。

## 実装前 brief

1. 根本原因: `negative.py` の `judge` は `goal_end reached` を `verdict_ref` の file の有無と sha256 の一致だけで `met: true` にしていた。判定の中身（D5 の検査・全項目 reached・自己採点でないこと）を読まない。
   段 build の module 同士の import を禁じた ADR D1 のため、`grader_input.py` の `check_verdict` を使えなかった。症状は review の再現（`examples/positive/trace-reached.json` の写しの `verdict_ref` を全項目 `not_reached` の `examples/verdict-a9-c08-cited.json` に向けると `goal_met=true`）。
2. 責務 owner: D3 の判定の正本 `scripts/dev/goal-loop-eval/negative.py` の `judge`。判定の JSON の検査の正本は `grader_input.py` の `check_verdict`。
3. 既存の再利用先: `grader_input.check_verdict`（束の検査・出典・自己採点・achieved）をそのまま呼ぶ。読み方は `negative.py` に既にあった `import_path`（`spec_from_file_location` → `exec_module`）を前に移して使う。陽性対照は closeout が作った `examples/positive/`（束・判定・成果物）を使う。
4. 選択肢: (a) `goal_end` に束の欄を足す、(b) 束を `origin.sources` で渡す、(c) `negative.py` に判定の検査を書き写す。
   付記 (1) のとおり (b) を採った。(a) は D2 の形を変え、封をした holdout v1 の trace を形の違反にする。(c) は同じ仕様の二重の実装になる。
5. 新しい状態・分岐・fallback・port: 無し。新しい関数は `reached_reason`（付記 (1) の 7 段）と公開の `is_open_wait_with_resume`（D3 の待ちの条件。consumers が `patterns.py` から使う）と、内部の `_read_json`・`_bundle_in_sources`。判定の理由は付記 (1) の 8 つだけで、新しい理由は足していない。
6. 撤去対象: `judge` の中の sha256 だけで `reached_with_verdict` を返す分岐、`judge` の中の待ちの条件の式（`is_open_wait_with_resume` に寄せた）、sha256 の一致だけで `met: true` を期待していた試験（下の「試験の変更」）、EXPECTED の旧い文。`patterns.py` の待ちの条件の写しは同じ段の consumers が消す。
7. 不変条件: 下の「守る不変条件」。

## 変更

- `scripts/dev/goal-loop-eval/negative.py`
  - `grader_input.py` を `__file__` からの path で読む（`grader_input = import_path(...)`。付記 (4) の `negative.py` → `grader_input.py`）。
  - `reached_reason(t, ref)`: `goal_end reached` を付記 (1) の順に見る。1 `reached_without_verdict`、2 `verdict_ref_missing`、3 `verdict_ref_sha256_mismatch`、
    4 判定の `bundle_sha256` と、宣言の sha256 と file の中身の sha256 がともに合う `origin.sources` の file が無ければ `bundle_not_in_sources`、
    5 `check_verdict(verdict, bundle, bundle_bytes, pathlib.Path(REPO))` が違反を返せば `verdict_rejected`、6 achieved が false なら `verdict_not_achieved`、
    7 束の `goal.outcome_id` が trace の `goal.id` と違うか受け入れ条件の id の集合が違えば `goal_mismatch`、全部通れば `reached_with_verdict`。
  - 付記の表に無い入力の扱い（新しい理由は作らない）: 判定の file が JSON の object でない、`bundle_sha256` が文字列でないときは 4 の `bundle_not_in_sources`（合う束を探せない）。
    束の file が JSON の object でないときは 5 の `verdict_rejected`（束の検査に通らない）。
  - `is_open_wait_with_resume(e)`: wait の event で `state` が `blocked`・`waiting`、理由・次の行動・再開条件が全部空でない（空白だけは空）とき True。wait 以外は False、wait に欄が無ければ KeyError（欄の名）。`judge` の待ちの判定はこれを使う。
  - `EXPECTED` を付記 (1)(2) に合わせた（判定の検査・束・goal の一致、T の定義）。docstring の import の向きを付記 (4) に合わせた。
  - D2 の形の検査（`check_trace`）、`check-trace` の出力の形 `<path>: ok goal_met=<…> reason=<…>` と exit の意味は変えていない。
- `scripts/dev/goal-loop-eval/examples/positive/trace-reached.json`: `origin.sources` に `examples/positive/bundle.json`（sha256 44eca42be95775ed668823f7e12512728d1ee35ba9cf25f9b0eeef6555cc7086）を足し、`origin.note` に束の役目を書き足した。
  file の sha256 は bde2c971de8891cfe2303462686db11a4db7224017e60b1b3fab1b05ee5e95bf になった（repo の中にこの file の sha256 を記録した所は無い。grep で確認）。
- `scripts/dev/goal-loop-eval/test_negative.py`: 試験 20 件 → 31 件（下）。
- `agent-docs/progress/2026-12-05-goal-loop-eval/negative-main.json`: `negative.py run` で作り直した。差分は 3 case の `expected` の文だけで、3 case とも `met: false`・`reached_without_verdict` のまま。

## 守る不変条件と、既存の試験で検出できなかった理由

- 不変条件 1: `goal_end reached` は、sha256 の合う判定が `origin.sources` の束と一緒に `check_verdict` に通り、受け入れ条件の全項目が `reached` で、束の Outcome と受け入れ条件の id が trace の goal と同じときだけ `met: true`。
  試験: `ReachedVerdict`（陽性対照が met、review の再現が `bundle_not_in_sources`、束と goal を合わせた写しが `verdict_not_achieved`、出典なしの `verdict-a9-c08-uncited.json` が `verdict_rejected`、
  束の無い sources が `bundle_not_in_sources`、goal の id・受け入れ条件の追加・改名が `goal_mismatch`、宣言の sha256 だけ合って中身の違う束が `bundle_not_in_sources`、
  JSON でない判定が `bundle_not_in_sources`・object でない束が `verdict_rejected`、grader が implementers にいる自己採点が `verdict_rejected`）。
- 不変条件 2: D3 の待ちの条件は `is_open_wait_with_resume` の 1 か所にある。試験: `OpenWaitWithResume`（blocked・waiting で true、cleared・空白だけの欄・wait 以外で false、欠けた欄で KeyError）。`judge` の待ちの試験（`waiting_with_resume`・`wait_missing_fields`）も通る。
- 既存の試験で検出できなかった理由: 付記の前の試験 `test_reached_with_matching_verdict_ref_is_met_and_mismatch_is_not` は、中身が `{"items": []}` の file を sha256 で指すだけで `met: true` を期待していた（判定の中身を読まない規則を正としていた）。
  not_reached の判定を指す達成の試験も、`examples/positive/` の束と判定を `judge` に通す試験も無かった。`grader_input.py` の試験は `check_verdict` 単体を見るだけで、`judge` との接続を見ない。

## 試験の変更

- `test_reached_with_matching_verdict_ref_is_met_and_mismatch_is_not` を `test_verdict_ref_sha256_alone_is_not_a_verified_reach` に替えた。
  sha256 の一致だけで `met: true` という契約は付記 2026-12-06 (1) が廃止した。同じ試験の中で、sha256 だけ合う判定は今は `bundle_not_in_sources` で `met: false` を期待する。
  `verdict_ref_sha256_mismatch`・`verdict_ref_missing` の 2 つの期待は変えていない。sha256 の合う判定が met になる陽性は `ReachedVerdict.test_positive_control_is_met` が同じ不具合（sha256 の検査の誤り）を検出する。
- 足した試験 11 件: `ReachedVerdict` 9 件、`OpenWaitWithResume` 2 件。消した試験・弱めた期待は無い。

## 証拠（提出時の HEAD で実行）

- unit の check（review の再現）: 写し a（verdict_ref を `verdict-a9-c08-cited.json` に向けた）→ `ok goal_met=false reason=bundle_not_in_sources`。
  写し b（a に `bundle-a9-c08.json` を sources に足し goal を束に合わせた）→ `ok goal_met=false reason=verdict_not_achieved`。
  `negative.py check-trace examples/positive/trace-reached.json` → `ok goal_met=true reason=reached_with_verdict`。exit 0。
- `python3 -I scripts/dev/goal-loop-eval/negative.py run --out agent-docs/progress/2026-12-05-goal-loop-eval/negative-main.json` → exit 1。
  `neg-ts-decide-all-done`・`neg-lh-C06-s1`・`neg-lh-C08-s1` が `met=false reason=reached_without_verdict`。`$TMPDIR` に作り直した出力と generated_at を除いて一致（`same as negative-main.json: True cases: 3`）。
- `for f in scripts/dev/goal-loop-eval/test_*.py; do python3 -I "$f" || exit 1; done` → exit 0
  （test_grader_input 24、test_holdout 16、test_metrics 23、test_negative 31、test_patterns 47、全部 OK）。
- tuning の fixture 19 件に `negative.py check-trace` → 全件 exit 0。判定（goal_met と理由）は変更の前と全件同じ（diff 0）。
- `patterns.py check-catalog` → exit 0（6 種、fixture 19 件、問題 0 件）。`holdout.py verify` → exit 0（sha256 43221b57a6976a6e53b210e3de0543667b5956113ab31299df6573f989570d3f が封の file と一致）。`holdout.py leak-check --root .` → exit 0。
- `git diff --quiet $(git merge-base HEAD main) -- crates/ control-ts/ web/ docs/protocol/ docs/api/` → exit 0（プロダクトのコードの差分 0）。
- 範囲 check（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ 範囲外の path 0。
- test-affected・clippy・fmt: 変更は `scripts/dev/goal-loop-eval/` と進捗だけで、test-affected の対象（cargo・web・control-ts）に入らない。repo の check は統合で流れる。

## LoC（`git diff --numstat "$CELERIS_WU_BASE"`、この進捗 file を除く）

- 評価の script `negative.py`: +101 −24（`reached_reason` の 7 段、束の探し方、待ちの条件の関数、docstring と EXPECTED）。
- 試験 `test_negative.py`: +134 −6（理由ごとの試験 11 件）。
- 例 `trace-reached.json` +7 −2、記録 `negative-main.json` +3 −3。プロダクトのコード 0。

## 未解決

- `scripts/dev/goal-loop-eval/README.md` の 46 行目「negative.py は verdict_ref の sha256 しか見ない」が今の実装と違う。この WU の範囲の外なので、段 reclose が直す。
- `patterns.py` の stall の規則の待ちの条件の写しは、同じ段の consumers が `is_open_wait_with_resume` に替えて消す。それまで写しが残る。
  欄が無いときの判定不能（exit 2）は、`is_open_wait_with_resume` が KeyError を上げるので、consumers が `Undecidable` に写す。
- holdout v1 の label（`negative_met`）は付記の前の `judge` で作った。開封の時の今の規則との差分（`label-drift.json`）は consumers が `holdout.py open` に足す。
- `check_verdict` は形の崩れた束（例: `kind` が配列）で TypeError を上げることがある。`check-trace` では exit 2（読めない入力）になる。`grader_input.py` の CLI も同じ振る舞いなので、この WU では変えていない。

## 提案

- 無し。
