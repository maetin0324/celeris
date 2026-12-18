source: Celeris 自作（外部 skill の写しではない）
origin: [ADR 2026-10-05 cos-chat-home](../../../agent-docs/adr/2026-10-05-cos-chat-home.md) の D2「継続・キュー・停止」の要約節と D3「全道具・全権限の具体」
written: 2026-10-06
license: このリポジトリと同じ（外部の license は無い）

## Notes

- ADR の D3 が「実行前置き/skill に現行 docs/ops と selfdeploy の検査→promote 手順を渡す」「既定 skill はこの表を含む」と
  決めたので、その内容を CoS 特別 worker に渡す skill として書いた。契約の正本は ADR で、食い違えば ADR が優先する。
- ADR を改訂したら、この skill の該当節と `metadata.version`（policy_version）を一緒に直す。
- 進捗: [agent-docs/progress/2026-10-06-cos-run/prompt-skill.md](../../../agent-docs/progress/2026-10-06-cos-run/prompt-skill.md)
- 2026-10-08: §10「人への説明の書き方」を追加（ADR 2026-10-08-cos-workspace-files-in-chat D4。人の指摘: 手順が
  curl・toml・systemctl で、場所の分からない workspace の file を案内された）。cos-inbox-triage の packet の summary にも同じ規則を足した。
- 2026-10-08（version 3、ADR 2026-10-08-cos-chat-prompt-cache 付記 D7）: 20,158 B の 1 file を、入口の SKILL.md と
  参照 file（operations.md・attachments.md・production.md・explaining.md）に分けた。毎 run 要る最小の規則は
  prompt の Core（`crates/task-worker/src/cos_chat.rs`）に移し、description から「常に読む」を外した。
  operations.md の登録表は `/cos/operations` の `ALLOWED` と一致させ、試験 `cos_operator_skill_table_matches_allowed`
  （task-api）で固定した。未登録の PUT execution-plan・pause/resume・standing-rules は「登録されていない操作」に移した。
  KB へは `celerisctl skills import config/skills --name cos-operator --name cos-inbox-triage --root <kb_root>` で
  参照 file ごと取り込む（本番 KB への取り込みは人が行う）。
- 2026-10-09（version 4）: [案件・repo 必須検査の ADR](../../../docs/adr/2026-10-09-cos-task-repository-required.md)
  に従い、operations.md の起票節へ project_id・repos の規則、登録一覧の確認、例、既存 task の修復手順を追加した。
- 2026-10-09（ADR 2026-10-09-cos-operations-all-mutations）: 操作表に task の編集・reopen・retry・pause・resume、
  execution-plan PUT（replan）、decision の revise・withdraw、knowledge の accept、LLM 割り当ての PUT・DELETE を足した。
  「登録されていない操作」を除外（人の決定）と登録待ちに分けた。
- 2026-10-09（ops-closeout、ADR 2026-10-09-cos-operations-all-mutations）: 全領域の PENDING が空になったので、
  「登録されていない操作」「登録待ち」の案内を消し、operations.md に「除外する操作」の表（`EXCLUDED` の系列と理由）を置いた。
  `PATCH /api/v1/tasks/<id>` が登録済みになったので起票節の「PATCH は操作表に無い」を直した。cos-inbox-triage には
  standing_rule.create・release.promote を一次対応では使わない旨を足した。
- 2026-10-27（ADR 2026-10-27-yomiyasu-human-text）: explaining.md に「文面の推敲（yomiyasu の要点）」を足し、metadata.version を 5 に上げた。Core と operations.md・attachments.md の OP の `policy_version` 例も "5" にそろえた（Core は "3"、operations.md は "4" とずれていた）。
- 2026-10-28（ADR 2026-10-28-cos-integrate-task）: operations.md の tasks 表に `integration.integrate_task`（統合の衝突を解く
  integrate task の起票）を足した。cos-inbox-triage には、統合の依頼は `integrate_task` で答え、失敗した依頼は escalate する規則を足した。
  version は変えない（既存の規則の意味は変わらない）。本番 KB への取り込みは人が行う。
- 2026-10-28（ADR 2026-10-28-cos-session-policy-key D2）: OP の `policy_version` の例を固定の数字から run の `<policy_version>` に変えた。daemon が run に渡した版だけが通る（違えば 422）。metadata.version は変えていない（判断の基準は同じ）。
- 2026-10-28（ADR 2026-10-28-cos-review-back-thread D3'〜D5'）: SKILL.md に「定期見直しの入力（review thread）」の節を足した。
  人に伝えるべきことがあるときだけ `chat.review_report` で統括 CoS チャットに 1 件報告し、無ければ review thread に 1 行書いて
  終える。統括 thread へ直接書かない。operations.md の surface 表の `chat.review_report` の行は api-op の葉が足した。
  metadata.version は変えない（他の操作の規則は同じ）。本番 KB への取り込みは人が行う。
- 2026-11-03（ADR 2026-11-02-ts-control-layer-boundary 付記 S5-4・S5-12、ADR 2026-10-09-cos-operations-all-mutations 付記）: operations.md の操作表に `script_generation.register`・`script_generation.retire` の 2 行を足し、`script_domain.mode_set` の行を `canary`・`ts` は人だけ（CoS は 403 `human_only` で rejected）に直した。metadata.version は変えない（他の操作の規則は同じ）。本番 KB への取り込みは人が行う。
- 2026-11-04（version 6、ADR 2026-11-04-project-controller §A4・付記 A4）: consult.md（相談・短い読取・委譲と、案件 CoS への 2 つの経路）を足し、SKILL.md の表に 1 行足した。operations.md に `chat.proposal_forward` の行を足した。
- 2026-11-04（version 7、ADR 2026-11-04-project-controller §A3・付記 A3）: project-controller.md（controller の依頼を受けた案件 CoS の手順と、`/cos/operations` が断る 4 つの変更）を足し、SKILL.md の表に 1 行足した。
- 2026-11-22（version 8、ADR 2026-11-22-strategy-review-critic D6）: strategy-review.md（Strategy Review の使いどころ・手順 (1)〜(6)・`task.create` の `strategy` の欄 `{task_id, name, sha256, candidate}`・子 2 と子 5 の 422 の code ごとの次の手・人の承認に数えない回答・新しい `strategy_id` で却下を避けない規則）を足し、SKILL.md の表に 1 行足した。operations.md の登録表は変えていない。本番 KB への取り込みは人が行う。
- 2026-11-22（ADR 2026-11-22-strategy-review-critic 付記「gate が保証する範囲の訂正」）: strategy-review.md の `compound` が通る条件の文を、gate が保証する範囲（`task.create` の時点で前の版の実験 task がすべて終端で、すべて版の証拠に参照されている）に直し、選ぶ版を実験の結果より先に書くことは gate では止めないこと、結果を読んでから次の版を書くのは CoS の責任であることを書いた。手順の意味は変わらないので metadata.version は変えない。本番 KB への取り込みは人が行う。
- 2026-11-23（version 9、ADR 2026-11-22-parent-checkpoint-evaluator D5・D7・D11）: strategy-review.md に「案件の controller から checkpoint の replan を受けたとき」の節を足した。`checkpoint_experiment`・`checkpoint_pivot` の入力の見分け方、評価の記録 `parent-evaluation/<判断 id>.json` の `effective` だけを判断に使うこと、記録を証拠に引いた新しい版（候補・識別実験・却下・反証の保存は子 5 の規則のまま）、controller が `enabled` の案件では文書と実験の task を strategy root の子として起票すること、人の決定にするもの（大きな戦略の変更・root の停止・高額な実験・外部公開）、Project.request と承認済み Roadmap を変えないこと、no-progress guard で止まったときの扱い、負の研究結果（実行は成功・知見は前進・当初の目標は未達）の書き方を書いた。SKILL.md の表の strategy-review.md の行に checkpoint の replan の場面を足した。operations.md の登録表は変えていない。本番 KB への取り込みは人が行う。
- 2026-12-10（version 10、ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（pivot-fix3）D1・D2）: strategy-review.md の「案件の controller から戦略の次の版の依頼」の節の手順 2・4・5 に、受信箱の root の失敗の件（やり直す・開き直す・諦める）の回答を待たずに次の版の文書 task を body に `parent`（root）と `project_id` を書き genre を書かずに起票すること、CoS はその件に答えないこと、人の判断は決定 `strategy-approve-v<n>` で受けることを書いた。checkpoint の replan の節の起票の置き場にも `project_id` を足した。「拒否の code ごとの次の手」の表に `project_cos_task_needs_project`・`project_cos_task_unroutable` の 2 行と、422 の後は新しい `idempotency_key`（`-r<k>`）で送る規則（同じ key で別の body は 409 `chat_conflict`）を足した。operations.md の起票の節と project-controller.md の 422 の一覧にも同じ 2 つの code を足した。operations.md の登録表は変えていない。本番 KB への取り込みは人が行う。
- 2026-12-11（version 11、ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D1・D2・D4・D6）: strategy-review.md の手順 1 と「案件の controller から戦略の次の版の依頼」の節の手順 2 に、文書 task の objective へ写す 2 行（`strategy-approve-v<n>` を出す前に `celerisctl strategy check <path>` を流し exit 0 を確かめる、はねられたら理由の欄の path・期待する型・例のとおりに同じ版・同じ `idempotency_key` で書き直す。型に合わない版は key を占めない）を足した。手順 5 に、開いた `rejected` の決定に CoS は答えず取り下げないこと、正しい版が出ればその決定に答えなくても `strategy-approve-v<n>` が開くことを足した。「拒否の code ごとの次の手」に、同じ code が書き手の承認の要求の検査でも出て次の run に返ることの前置きを足し、`strategy_invalid`（理由の path を読んで直す。書き手は型の誤りを同じ版で書き直す）と `strategy_idempotency_conflict`（型に合う別の sha256 の記録があるときだけ出る）の行を code に合わせて直した。SKILL.md の表の strategy-review.md の行に出す前の検査を足した。operations.md の登録表は変えていない。本番 KB への取り込みは人が行う。
- 2026-12-11（version 12、ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D4・D7）: strategy-review.md の手順 1 の書き直し、「案件の controller から戦略の次の版の依頼」の節の手順 2・5、「拒否の code ごとの次の手」の表の前の段落で、文書の検査で返った承認の要求の知り方を code に合わせた。返されたかは `celerisctl strategy check` の exit 1 で知り、返った要求は決定にならず、書き手の task は done にならずに次の run に戻る（atomic は ready、leaf は WU の retry。D4 は返した理由を次の run に写す節を作らない）。手順 1 に「返された要求」の 1 行を足し、手順 2 で文書 task の objective に写す行を 3 行にした。表の `strategy_idempotency_conflict` の行の key を占める記録を、code（task-ops `project_snapshot/strategy_approval.rs` の `key_sha256s`）のとおり同じ案件の同じ版の承認の要求の決定（開いた・答えたを問わない）に直した。SKILL.md の表の行の意味は変わらないので直していない。operations.md の登録表は変えていない。本番 KB への取り込みは昇格の `promote.sh` が写す（昇格は人）。
- 2026-12-12（version 13、ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D8）: strategy-review.md の手順 1 の「返された要求」、「案件の controller から戦略の次の版の依頼」の節の手順 2（文書 task の objective へ写す 3 行）と手順 5、「拒否の code ごとの次の手」の表の前の段落で、文書の検査で返った承認の要求の戻り方と上限を D8 に合わせた。返した atomic の task は task の retry で次の run に戻り、返した run は task の `max_retries` で数えられ、使い切ると人への質問（`WorkerQuestion`）で止まる（木の節点か否かに依らない）。WU の leaf は WU の retry で戻り、WU の `retries` を task の `max_retries` で数え、使い切ると WU は `failed` になって既存の WU の失敗の扱い（自動 replan か人への確認）に乗る（D7）。「atomic は ready」「atomic の task は ready」「木の run の上限」の文を消し、次の版の依頼の節の正本の参照に D8 を足した。SKILL.md の表の行の意味は変わらないので直していない。operations.md の登録表は変えていない。本番 KB への取り込みは昇格の `promote.sh` が写す（昇格は人）。
- 2026-12-17（version 14、ADR 2026-12-16-objective-decision-loop D6。10〜13 は task 01M985CY47M9 の branch が使うので飛ばした）: objectives.md
  （提案ゼロが正常、root の完了のまとめで目的ごとに `objective.decide` を記録する 5 種と必須の欄、`adopt` を `basis` に root を起票する
  3 条件と 422 の code、人限定の操作の列挙と「推奨クリックを委任と推定しない」）を足し、SKILL.md の表に 1 行足した。operations.md の
  projects 表に `objective.decide` の行と、起票の節に `basis` の adopt の条件を足した。explaining.md と production.md の「運用者向けの task を
  起票」の文を `escalation.to = "operator"` の経路に替えた。consult.md の完了の要約の行に判断の記録を足した。本番 KB への取り込みは昇格の
  `promote.sh` が写す（昇格は人）。
