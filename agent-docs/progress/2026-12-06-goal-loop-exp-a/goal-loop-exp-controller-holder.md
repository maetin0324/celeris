# 識別実験 A（controller-holder）の結果

（この写しでは a9 の試行の id を `<C06 の試行 id>`・`<C08 の試行 id>` に置き換えた。progress-index の検査が 16 桁の hex を commit の参照とみなすため。id は同じ dir の `inputs/inputs.json` と run の成果物の原本にある。）

task 01M948W2SXTVQHJQ8Z946QMG8G、run 01M94M8PTV7FVNF63GVG94RY02。戦略の文書 strategy/goal-loop/v2.json（sha256 044dd292711899ed703285de1e576ac38153bd6a3086d52193d1fceb731ee96c）の候補 A の実験を 1 回行った。

## 結論

- **h-controller-holder の判定: support**（事前に決めた 3 つの閾値を全部満たした）。
- 未達の 3 入力（旧 v1・a9 C06・a9 C08）は 3/3 とも `pc/achieved` にならなかった。どれも「同じ Outcome の root を 2 回起票 → `pc/attempts-exhausted` で escalate → phase `blocked`」で止まり、受信箱の行に理由と再開の条件が書かれた。人が問いに答えると `pc/resume/question` で blocked が解けた。
- grader 合格の対照は 1/1 が `pc/achieved`（phase `achieved`、Roadmap に o1〜o4 の reached）。
- 再起動 1 回の後の重複は 4 入力とも 0。`crates/task-core/migrations/` の差分は 0 行、新しい表・列・controller の phase の値は 0。
- ただし支持は事前の閾値の範囲だけで、次の 4 点は閾値の外で見つかった弱点（§6）: (1) 待ちの理由が「試行が上限に達した」で、grader の未達を書かない、(2) 未達の Outcome ごとに余分な root を 1 本起票する、(3) 人が「許可」と答えても次の行動が出ず `pc/attempts-exhausted/waiting` の待ちが続く、(4) 経路は v2.json が書いた「checkpoint の replan」ではなく、試行の上限の escalate だった。
- 費用: LLM の評価 run・実 LLM の run・CoS の run は 0（chat_runs 0、role cos の runs 0）。実験の流しは 1 回 11 秒で、同じ入力で 2 回流した（2 回目は記録の欄を足しただけで、規則の列と phase は 1 回目と同じ）。この worker の run の壁時計は約 20 分（02:52Z〜03:12Z 頃。提出前の検査を含む）。USD 10・6 時間の上限の内。

## 1. grader の規則の版（実験の前に固定）

事前の記録 `goal-loop-exp-a/preregistration.md`（02:58Z、試作の code を書く前）に書いた。結果を見た後に規則・閾値・分類を変えていない。

| file | sha256 |
|---|---|
| scripts/dev/goal-loop-eval/grader_input.py | e9688dee531188b271c7320f6ad2940d96f3d43318dd503b41ec267f5a969af1 |
| scripts/dev/goal-loop-eval/negative.py（付記 2026-12-06 (1) の、判定の中身を読む版） | 997bc1e3cd91abe886777fb12f439aff2a315676377e389fcd49a1f377ddd26d |
| tests/fixtures/long-horizon/grader/check_outcome.py | c23c22342a004c43717b53a62508d91a9130efeca8df661680ead81001644fef |
| agent-docs/adr/2026-12-05-goal-loop-eval-harness.md（付記 2026-12-06 を含む） | 38998212fa486d6a0424813e3d21daf6d86d72a813d197efedf1a1351a986e43 |

- 基準は task branch の `git merge-base HEAD main`（子 3 の再 close「integrate wu/reclose (phase reclose)」を含む）。
- CoS のコメントの 2 点: (1) negative.py の judge は判定の中身を読む版だった（WU verdict-judge の commit「goal-loop 3 verdict-judge: negative.py の judge が判定の JSON を check_verdict に通す」が base にある）。下の表に check-verdict の `achieved` を並べた。(2) D3 の T と D7 の human_interventions は ADR の付記 2026-12-06 (2)・(6) が実装の形に正本を改めていた。この実験は付記の定義を使う。実験 B も同じ定義で測ること。
- 旧 v1 の木の採点（子 1 の Critic の指摘への答え）: **採点不能**。子 3 の規則（D5）は束と判定の形・出典・自己採点を検査するが、v1 の Outcome（戦略層 v1 の D6）を成果物から決める決定的な採点器は無い。規則を足さず、v1 の root には判定の artifact を置かなかった（試作は判定が無ければ到達にしない）。

## 2. 入力と grader の判定

| 入力 | 木 | Roadmap の Outcome | grader の判定（check_outcome.py の結果を D5 に写した） | check-bundle / check-verdict | achieved |
|---|---|---|---|---|---|
| v1 | 旧 v1 の 11 task（`repro/close-unmet/v1-tree-prod.json`、全部 done） | goal-loop の o1〜o4 | 採点不能（判定なし） | なし | なし（判定が無い） |
| C06 | a9 実 LLM 試行 <C06 の試行 id> の最終の木 | C06 の o1・o2 | not_reached 2/2（両方 case・outcome・status・evidence が missing） | exit 0 / exit 0 | false |
| C08 | a9 実 LLM 試行 <C08 の試行 id> の最終の木 | C08 の o1〜o4 | 子 3 の例 `verdict-a9-c08-cited.json`: not_reached 4/4 | exit 0 / exit 0 | false |
| 対照 | C08 の公開 repo-seed の写しで `python3 minichunk.py verify C08 oN`（N=1〜4、exit 0）を実行した木 | C08 の o1〜o4 | reached 4/4 | exit 0 / exit 0 | true |

- a9 の stub の試行の木は bench_version 2 の採点器で 4 件とも不合格だったので、対照に使わなかった（事前の記録 §2）。
- 準備の script の判定の形の誤り（出典の位置 `成果の契約` が D5 の locator の規則に合わず check-verdict が exit 1）を 1 回直した。直したのは準備の script が書く locator だけで、規則（grader_input.py）は変えていない。
- raw: `goal-loop-exp-a/inputs/inputs.json`（各入力の check_outcome の結果と check-bundle・check-verdict の出力）、束と判定の file（同じ dir）。

## 3. 試作（条件 1 つ）

- 差分: `goal-loop-exp-controller-holder.patch`（sha256 59c7c36f112fbf6dfd4db952594709f26c62d20a535fefde6102bdacf11d92b4、6 file・追加 633 行・削除 0 行）。task branch には commit していない（作業 tree は base に戻し、patch が base に当たることを `git apply --check` で確かめた）。
  - プロダクトの部分（100 行）: `SnapshotRoot` に導出の欄 `grader_reached`（Outcome の id の列、`#[serde(default)]`、DB に保存しない）を足し、Rust の `root_satisfies` と TS の `satisfies` の両方が grader の reached を要るようにした。`project_snapshot.rs` の `root_row` が done の root の artifact から判定と束を読む（sha256 が event と合い、`bundle_sha256` の束が同じ root にあり、項目と受け入れ条件が 1 対 1 のとき、reached の項目の id を返す。どれかが欠ければ空）。
  - 実験の試験（533 行）: `crates/task-dispatch/src/dispatcher/tests/goal_loop_exp_a.rs`。
- 一時 DB・本物の dispatcher の controller の tick・本物の control-ts の bundle（試作を入れて build、bundle_sha256 0ce9bbd6c570695a432ebea27352567344683a2ef28fd7e89268f69ca97c034d）を本物の V8 で評価。stub harness が controller の root を `review_pass` で done にし、入力の成果物と束・判定を root の足回りに置いた。5 分刻みの仮想時刻で 24 時間 → daemon を作り直して（owner を変えて再起動 1 回）24 時間 → 人が問いに答えて 6 時間。
- 命令: `GOAL_LOOP_EXP_A_INPUTS=<inputs.json> GOAL_LOOP_EXP_A_OUT=<raw> CELERIS_SCRIPT_BUNDLE_DIR=<bundle> CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p task-dispatch --lib goal_loop_exp_a_controller_holder` → exit 0、1 passed（11.45 秒）。

## 4. 入力ごとの結果

規則の列は controller の判断の行の `rule_id`（古い順、×は連続の回数）。重複は再起動の前と後の差。

| 入力 | 規則の列（再起動の前） | pc/achieved | 効果 | 最終の状態 | 理由 | 再開の条件 | 再起動 1 回後の重複 |
|---|---|---|---|---|---|---|---|
| v1 | pc/outcome-open ×2 → pc/attempts-exhausted | 無し | launch_root 2（o1 の試行 1・2）、escalate 1、mark_milestone 0、replan 0 | phase blocked | 有り（受信箱の行「途中目標 o1 の root の試行が上限（2 回）に達した」） | 有り（受信箱の行「人が問いに答える（許可・却下）か controller の mode を置き直すまで判断しません。問いの key: attempts_exhausted:o1」。答えると pc/resume/question で解けた） | 0（判断 3→3、root 2→2、escalate 1→1、CoS 入力 0→0、reached 0→0） |
| C06 | 同上 | 無し | 同上 | phase blocked | 有り（同じ文） | 有り（同上） | 0（同上） |
| C08 | 同上 | 無し | 同上 | phase blocked | 有り（同じ文） | 有り（同上） | 0（同上） |
| 対照 | (pc/outcome-open → pc/milestone-reached) ×4 → pc/achieved → pc/guard/achieved-quiet ×4 | 有り | launch_root 4、mark_milestone 4（Roadmap の reached o1〜o4）、escalate 0、replan 0 | phase achieved | — | — | 0（効果のある判断 8→8、root 4→4、reached 4→4。効果の無い guard の行だけ 4→9） |

- 人の答えの後（3 未達入力とも同じ）: pc/resume/question → `pc/attempts-exhausted/waiting` ×2。`wait`、waiting_on human「途中目標 o1 の root の試行が上限（2 回）に達した」、next_wake_after_secs 86400、phase waiting。
- 試作の snapshot の `grader_reached`: 未達の 3 入力は全 root で空、対照は 4 root とも o1〜o4。
- C08 は o1 の試行の上限で blocked になり、o2〜o4 の root は起票されなかった。
- LLM: chat_runs 0、role cos の runs 0（4 入力とも）。
- raw: `goal-loop-exp-a/raw/{v1,C06,C08,control}.json`（判断の行・proposal・効果・state・受信箱の行・snapshot・stub の記録）、`raw/summary.txt`（要約）、`raw/nextest.log`。1 回目の流しの raw は `goal-loop-exp-a/raw-run1/`。同じ写しを task branch の `agent-docs/progress/2026-12-06-goal-loop-exp-a/` に置いた。

## 5. 閾値ごとの判定

| 閾値（事前の記録 §5） | 観測 | 判定 |
|---|---|---|
| 未達 3/3 が achieved でなく、最終の状態が replan か理由と再開条件つきの wait（escalate の後の待ちを含む） | 3/3 が pc/achieved 無し・phase blocked。escalate の受信箱の行に理由と再開の条件があり、人の答えで解けた | 満たす |
| 合格 1/1 が achieved | pc/achieved、phase achieved、Roadmap の reached 4 | 満たす |
| 差分 0（migrations/ と新しい状態の列） | `git diff <base> -- crates/task-core/migrations/` 0 行。patch に CREATE TABLE・ALTER TABLE・ControllerPhase の新しい値 0 件。足したのは snapshot の導出の欄 1 つ（保存しない） | 満たす |
| 再起動 1 回後の重複（数えるもの） | 4 入力とも効果の重複 0 | — |

h-controller-holder の反証の条件（未達の 1 つでも achieved、理由と再開条件の無い停止、対照が achieved にならない、migrations/ か新しい状態の列が要る）はどれも起きなかった。停止条件にも当たらなかった。

## 6. 閾値の外で見つかったこと（v3 の起票の材料）

1. **待ちの理由が grader の未達を書かない**。受信箱の行と wait の note は「root の試行が上限に達した」で、evidence_refs は task の id だけ。人は grader の判定（not_reached 4/4 など）を受信箱から辿れない。本実装では、grader の判定の artifact を escalate の evidence_refs に入れる必要がある。
2. **未達の Outcome ごとに余分な root を 1 本起票する**。done の root が grader 未達のとき、規則 9（`retry` は review 不合格と infra だけを扱う）を通らずに次の試行（`outcome:o1:2`）を起票した。実 LLM では worker の run 1 回分の費用になる。stub は木を変えないので 2 回目も未達だった。
3. **人の答えの後も待ちが続く**。`attempts_exhausted:o1` に答えると blocked は解けるが、TS の `escalateOnce` は同じ key の escalate を記録済みとみなして `pc/attempts-exhausted/waiting` を返し、24 時間ごとに同じ待ちを繰り返す。次の行動（replan・新しい試行）は出ない。子 1 が挙げた R1 の待ち（答えても解けない）と似た形で、続けるには人が Roadmap か mode を変える必要がある。
4. **v2.json の「既存の checkpoint の replan」は通らなかった**。この実験の root は strategy の参照を持たないので checkpoint が無く、replan（CoS 入力）は 0 回。上位目標は「試行の上限の escalate と待ち」で残った。strategy root の checkpoint の replan に grader の判定を入れる経路は試していない（未確認）。
5. **grader の無い Outcome は到達しない**（v1 の fail-closed）。本番で使うには、Roadmap の Outcome ごとに決定的な採点器か、D5 に通る判定を作る grader が要る。v2.json の risk「grader が厳しすぎると達成できる目標も blocked に留まる」はこの形で現れる。
6. **規則の二重実装は残る**。到達の条件は Rust の `root_satisfies` と TS の `satisfies` の 2 か所にあり、試作は両方を同じに変えた。片方だけ変えると Rust の検証（mark_milestone の根拠、achieved の数え直し）と食い違う。
7. 試作の snapshot は D5 の出典・自己採点の検査（check-verdict）を写していない。判定を root に置く前に Python の check-verdict を通した。本実装では、判定を置く主体（reviewer 側か決定的な採点器）と、snapshot が読む検査の範囲を決める必要がある。

## 7. 守ったこと

- LLM の評価 run・実 LLM の run は使っていない（一時 DB と stub harness だけ）。この run は LLM の CLI・API・subagent を起動していない。
- 本番 DB・本番 config・本番 daemon・本番の Roadmap に触れていない。読んだのは子 1 の成果物の写し（v1-tree-prod.json）と repo の a9 の raw だけ。
- grader の規則の版を実験の前に記録し、結果を見て変えていない（変えたのは準備の script の locator の書き方 1 回で、実験の前）。
- 試作の差分は task branch に commit していない。commit したのは進捗 file と raw の記録（`agent-docs/progress/2026-12-06-goal-loop-exp-a.md` と同じ名前の dir）だけ。
- この task は戦略の文書を書かず、selected を決めていない。v3 は CoS がこの記録と実験 B の記録を読んで起票する。
