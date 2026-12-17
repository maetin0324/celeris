---
title: pivot-fix6 repair-stub-wait — 診断では待ちを再現せず、原因未確定
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: blocked
updated: 2026-12-13
---
# repair-stub-wait（pivot-fix6）

修復は未完了。LLM 0 の診断を1回実行し、変更なしの手順は exit 0（launcher 147秒、試行142秒）だった。
元の `integrate-verify/1797189646976-0.log` の待ちは再現しなかった。消えた raw・DB は復元していない。
原因の owner、環境原因とも未確定で、再実行成功を修復と扱わない。コード・環境・上限は変更していない。
受け入れ条件0・1は未達、条件2は今回の診断に限り通過。原因に対応する `test_stub_wait_` はまだ作れない。

## 調査前 brief（実装はしていない）

1. 根本原因: 未確定。元ログは launcher exit 1（403秒）、試行 wall_limit（306秒）、phase waiting、root failed の概要だけ。
2. 責務 owner: 調査対象は `stub_harness.py::stub_cos_strategy_next`・`write_strategy_next` と `driver.py::Trial.wait_end`。
   製品側の controller 入力は architecture-map の Project Controller 行にある `project_decider_ts.rs` と
   `task-core/src/chat/project_controller_input.rs`。元の待ちをどの owner が生んだかは未確定。
3. 再利用先: 既存 `test-strategy-pivot-stub.sh`、raw の ops/facts、stub-run.jsonl、`test_stub_cos.py` の FakeApi・時計差し替え。
4. 選択肢: 状態・run・controller 入力を同時に保存する診断を選択。再現しない状態での修復、上限延長、単なる再試行での完了は採らない。
5. 新しい状態・分岐・fallback・port: 無し。観測 script は run の artifacts にのみ置いた。
6. 撤去対象: 無し。
7. 不変条件: 300秒上限、全 assert、代役の承認規則、費用と評価の数え方、end 後の run 0 を維持する。
   既存手順を無変更で実行し、git diff でコード差分0を確認する。

## 保存した証拠

以下の `A` は絶対 path
`/local/celeris/data/workspaces/01M9PGVBDE0TQCM7S1QCSPPV80/artifacts/repair-stub-wait`。
記録に挙げる file はこの配下に保存済み。一時 dir への参照だけを証拠にしていない。

- `A/original-integration.log`: 元の統合ログの写し。ここに示された旧 out は既に無い。元の op/run の時系列は不明。
- `A/diagnose.py`: 下の指定 command を子 process として実行し、今回作られた一時 DB だけを `mode=ro` で2秒ごとに読む観測 script。
  CPU 負荷は注入しない。表が変わった場合だけ全行の写しを `timeline.jsonl` に追記する。DB・daemon の動作は変更しない。
- `A/timeline.jsonl`: tasks、runs、chat_runs、chat_messages、project_controller_state、project_controller_decisions、project_wakes、events、decisions。
  `A/<表名>.json` は各表の最後の観測。2秒の観測間隔内の一時状態は全て捕捉できるとは限らない。events と完了行の時刻で補う。
- `A/diagnostic-inputs/C11-new-s1/`: 実行中に写した request.json と daemon.log（最終停止時の全量を保証するものではない）。
  controller 入力を受けた CoS の request.json も保存した。`A/stub-records/` に stub-run.jsonl を保存。
- `A/diagnostic-out/`: 手順の出力を終了後にコピーした全 raw。ops、facts、grade、strategy-pivot-stub/summary.json・launcher.log。
- `A/diagnostic.log` と `A/exit`: 手順全体の stdout/stderr と exit 0。

実行 command（1回のみ、実 LLM 0、本番・外部通信なし）:

```sh
d=$(mktemp -d "${TMPDIR:?}/pivot-fix6-repair.XXXXXX")
bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"
```

## 今回の時系列（UTC、2026-12-13）

| 時刻 | DB / run / op の事実 |
|---|---|
| 19:53:24.224 | v1 文書 task done。worker 2本と reviewer 1本が完了 |
| 19:53:57.528 | pc/outcome-open が root `01M9RFG6H96P0GM9SWRXM5A9V8` を起票 |
| 19:54:04.466 / 21.150 / 47.69付近 | root の review が3回不合格。計測 value 320、threshold 8。最初の root を反証する台本どおり |
| 19:54:48.792 | pc/review-failed/strategy-replan が applied。message `01M9RFHRKBT9C6K5TM2F6ZHE2F` を投入 |
| 19:54:48.8–48.926 | CoS run `01M9RFHRKKC6MQ3XHAFHMT0EDP` が入力を処理、message completed。422 needs_project → 422 unroutable → 200、v2 task `01M9RFHRPHV0VXJWCK9F1HD0DR` を作成（op 87.2秒） |
| 19:54:48.961–49.227 | v2 worker run `01M9RFHRQRC9DARHV5KP7VH7SE` が型違反の文書を書く。要求は書き手へ差し戻された |
| 19:54:59.261–59.646 | run `01M9RFJ2SHSVS6T1KHANM2CS13` が check exit 1 → 書き直し → exit 0 |
| 19:55:00.503 | strategy_v2 承認（op 98.5秒）。human wake の coalesce_until は19:55:30.503 |
| 19:55:10.937 | v2 文書の reviewer 完了、task done。strategy_critic pass |
| 19:55:30.610 / 31.840 / 31.993 | pc/checkpoint/evaluate → pc/checkpoint/act → pc/review-failed/strategy-next |
| 19:55:32.048–33.482 | 2本目の root の worker・reviewer が完了、root done |
| 19:55:36.523 | end=achieved（op 134.5秒）。pause status 200、drain 2秒、timed_out [] |

今回の waiting は、v2 の書き直し・承認と記録された30秒の coalesce を経て解けた。
controller 入力の欠落、CoS の起票失敗、v2 の承認待ちの固着は今回観測していない。
最初の root が failed であること自体は台本どおりであり、元ログの `roots=failed` だけでは停止点を決められない。

全 assert が通過。strategy_v2 1件、unanswered 0件、root statuses [failed, done]、goal_grader o1 reached。
end 後の task_runs・chat_runs・unparsed は全て []。pilot-gate の usage/cache/USD/drain の欠測は全て0。
これは stub の経路確認であり、実 LLM の有効性の証拠ではない。

## 検査（提出時の HEAD、基準 `$CELERIS_WU_BASE`）

- `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py -v`: exit 0、35 tests。既存試験の baseline。修正前後の証明ではない。
- `bash scripts/dev/test-affected.sh --list`: exit 0、対象 crate 無し（出力0行）。
- `bash scripts/dev/test-affected.sh`: exit 0。repo-health pass、fail_grade 0、new 0。検査器126試験と gate 7件が通過。文書だけなので crate 試験は対象外。
- `cargo clippy --workspace -- -D warnings`: exit 0（vendor deno_core の既存 deprecated warning 1件）。
- `cargo fmt --all -- --check`: exit 0、差分無し。
- `sh scripts/dev/check-doc-links.sh`: exit 0。`sh scripts/dev/check-adr-numbers.sh`: exit 0（496 files）。
- `sh scripts/dev/progress-index.sh --check`: exit 0。
- `git diff --quiet "$CELERIS_WU_BASE" -- scripts crates tests control-ts`: exit 0。手順・stub・driver の保護対象を含めコード差分0。
- 検査ログは `A/test-affected.log`・`clippy.log`・`fmt.log`・`doc-links.log`・`adr-numbers.log`・`progress-index.log`。
  同期・rebase は行っていない。変更はこの記録だけ。

## 未解決・plan_issue

元の失敗の op/run/controller 入力が失われ、今回の1回の診断も成功したため、許可範囲の修復箇所を確定できない。
環境が原因という証拠も無い。負荷・時間不足と推測せず、上限を延ばさず、根拠のないテストや修復を足さない。
この WU を修復完了として統合へ進めない。設計変更を採用していないため ADR は変更していない。

## 提案

次の計画では、失敗時の raw を確実に残す観測を統合 check に付け、失敗時の最終 controller 判断、未消費 wake、CoS 入力と run、
v2 task の状態を保存する。現在の launcher は一時 DB を EXIT trap で削除し、統合 check の out も一時 dir にある。
観測の追加を計画に含めた後、失敗の証拠から owner を絞って時計注入・出来事待ちの回帰試験と修復を行う。
launcher を変える場合は今回の許可範囲外なので範囲変更が必要。製品コードの変更が必要だと確定したわけではない。

## 本番への移行

無し。記録だけの変更。本番・製品コード・試験用コード・設定・承認・評価条件を変更していない。

## commit

- `pivot-fix6 repair-stub-wait: preserve diagnostic evidence and report unresolved wait`
