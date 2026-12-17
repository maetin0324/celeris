source: Celeris 自作（外部 skill の写しではない）
origin: [ADR 2026-10-05 cos-chat-home](../../../agent-docs/adr/2026-10-05-cos-chat-home.md) の D3「一次対応の起動とルーティング」「人に回す基準」「代答・取り消し・差し戻し」「Discord 通知」
written: 2026-10-06
license: このリポジトリと同じ（外部の license は無い）

## Notes

- ADR の D3 が「実行前置き/skill に現行 docs/ops と selfdeploy の検査→promote 手順を渡す」「既定 skill はこの表を含む」と
  決めたので、その内容を CoS 特別 worker に渡す skill として書いた。契約の正本は ADR で、食い違えば ADR が優先する。
- ADR を改訂したら、この skill の該当節と `metadata.version`（policy_version）を一緒に直す。
- 進捗: [agent-docs/progress/2026-10-06-cos-run/prompt-skill.md](../../../agent-docs/progress/2026-10-06-cos-run/prompt-skill.md)
- 2026-10-08（ADR 2026-10-08-cos-chat-prompt-cache 付記 D7）: 受信箱スレッドの run と、受信箱の件を渡された run にだけ
  mount するようにした（`task-dispatch` の `cos_chat_skills`）。通常のスレッドには載らない。policy（version 2）は変えていない。
  cos-operator の §5・§10 への参照を production.md・explaining.md に直した。
- 2026-10-27（ADR 2026-10-27-yomiyasu-human-text）: §6 に人が読む文面の規則（yomiyasu の要点）を足し、policy_version を 3 に上げた。config の `[cos.triage] policy_version` の既定も "3"。
- 2026-10-28（ADR 2026-10-28-single-human-window-general-cos）: §10（窓口は統括 CoS 1 本、札、`chat.relay_forward` による取り次ぎ、統括 CoS は案件の件に答えない）を足し、policy_version を 5 に上げた。config の `[cos.triage] policy_version` の既定も "5"。
- 2026-10-28（ADR 2026-10-28-cos-routine-delegated-answers）: §2 の表を `[cos.triage] human_required` の新しい分類に合わせ、
  §3 に定型の代答 4 種類（承認済みの枠の内側・上限の一度だけの引き上げ・文書化済みの既定・作業方針の補足）と `basis` の形を足した。
  answer は `basis` 必須（API が 422 で拒否する）。policy_version を 6 に上げた（版 5 は同じ日の窓口 ADR が使った）。config の `[cos.triage] policy_version` の既定も "6"。
- 2026-10-28（ADR 2026-10-28-cos-session-policy-key D2）: resolve の `policy_version` を run の `<policy_version>` から取るように §の例と説明を直した。daemon が run に渡した版だけが通る（違えば 422）。判断の基準は変えていないので policy_version は 6 のまま。
- 2026-10-28（ADR 2026-10-28-cos-review-back-thread D3'〜D5'）: §12（定期見直しの run は review thread で走り、伝えることがある
  ときだけ `chat.review_report` で統括 CoS チャットに報告する。この run からは受信箱の件を resolve しない）を足し、mount 先の
  説明を `launch.rs` の現行（統括・案件・review の thread にも mount）に合わせた。受信箱の件の判定基準は変えていないので
  policy_version は 6 のまま（config の `[cos.triage] policy_version` も変えない）。
- 2026-10-29（ADR 2026-10-29-phase-integration-auto-repair）: §2 の追加の規則に、段の統合の依頼は daemon の merge repair WU が
  尽きた後にだけ受信箱に出て CoS は escalate すること、古い依頼は daemon の sweep が自動の解消へ戻すことを足した。段の依頼には
  前から `integrate_task` の選択肢が無く CoS は escalate していたので、判断の基準は変わらない。policy_version は 6 のまま
  （config の `[cos.triage] policy_version` も変えない）。
- 2026-10-29（ADR 2026-10-29-cos-review-rework-reopen）: §2・§3 に定型の代答 (e) `review_rework`（reviewer の技術的な差し戻しで
  failed になった task の開き直し、同じ task で 2 回まで、同じ差し戻し文の繰り返しは不可）と、(e) にせず人へ回す条件を足した。
  policy_version を 7 に上げた。config の `[cos.triage] policy_version` の既定も "7"。
- 2026-10-30（ADR 2026-10-30-cos-plan-conforms-approve）: §2・§3 に定型の代答 (f) `plan_conforms`（おかしなところの無い計画の
  承認。推奨の `approve` だけ、待っている版の id、未回答の決定なし、課金・node-h・外部公開・破壊的・本番の段は前の `review: human` の段か
  人の承認の内側、24 時間に 3 版以上の再版は不可）と、(f) にせず人へ回す条件を足した。計画の承認の `approve` は (a) か (f) でだけ答える。
  policy_version を 8 に上げた。config の `[cos.triage] policy_version` の既定も "8"。
- 2026-10-30（ADR 2026-10-30-cos-job-wait-extend）: §2 にクラスタ job の待ちの上限の認可の行を、§3 に定型の代答 (g) `job_wait_extend`
  （job が全て待ちのままの上限到達に `once` ＋ note「延長」だけで答える、同じ job で 3 回まで）と、(g) にせず人へ回す条件を足した。
  policy_version を 9 に上げた。config の `[cos.triage] policy_version` の既定も "9"。
- 2026-10-30（ADR 2026-10-30-plan-conforms-human-guards、ADR 2026-10-28-cos-routine-delegated-answers 付記 A5）: §2 の表に計画の承認の
  人へ回す行（human check、計画の検査の失敗、`near_limit:` など費用・上限の理由、前の版の承認以降の目的・受け入れ条件の編集、守りの無い
  危うい段）を、追加の規則に危うい段の 6 種（`billing`・`node_hours`・`production`・`external_publish`・`destructive`・`secrets_permissions`）を、
  §3 の (f) に `guarded_stages[].kind`（必須）と新しい拒否（403 `cos_human_required`・422 `cos_basis_plan_needs_human`）を足した。
  policy_version を 10 に上げた。config の `[cos.triage] policy_version` の既定も "10"。
- 2026-11-04（ADR 2026-11-04-project-controller 付記 A7）: §2 の追加の規則に人の許可範囲（authority ledger）の行を足した
  （聞く前に `authority.check` を読む、提案は `authority.grant_propose`、basis の refs の種類 `authority_grant` は `human_required` を
  解除しない）。policy_version を 11 に上げた。config の `[cos.triage] policy_version` の既定も "11"。
- 2026-11-11（ADR 2026-11-11-cos-fallback-timing）: §7 の退避の説明を全種類の「一次対応の後だけ送る」と送信前の判定の取り下げに直した。§11 の「人へ直接回った件」の説明も §7 と同じ規則に直した。判定の基準は変えていないので policy_version は 11 のまま（config の `[cos.triage] policy_version` も変えない）。
- 2026-11-12（ADR 2026-11-12-cos-triage-scope）: 人に残す件の列挙（§0）以外は CoS が `task_scope`（根拠つき）で答える方針にし、
  定型の (c) `documented_default`・(d) `work_guidance` を `task_scope` に置き換えた。escalate に宛先 `to`（`human`・`operator`）を足し、
  operator 宛ては Discord に送らない。計画の承認で未回答の決定があれば先に決定に答える流れを書いた。policy_version を 12 に上げた。
  config の `[cos.triage] policy_version` の既定も "12"。
- 2026-11-12（ADR 2026-11-12-discord-person-or-operator）: 推奨が人に残す選択肢でなければ人に回さず、CoS が推奨を答えて人の部分を
  `answer.note` で後の問いにする規則（§0・§3）、escalation packet の `reserved_options`（§6）、送る直前の再確認と古い revision の
  閉じ方（§7）を足した。policy_version を 13 に上げた。config の `[cos.triage] policy_version` の既定も "13"。
- 2026-12-16（ADR 2026-12-15-reviewer-not-judged-failure 付記 A5）: §3 の answer の箇条に、reviewer が判定できなかった failed の件の
  答え方を足した（推奨が `rereview` の件は `task_scope` で `rereview` を答え、refs に同 ADR を入れる。`review_rework` の `reopen`・`retry` は
  使わない。供給側の上限の件も cooldown を待たずに答える。推奨の無い未判定の件は `operator` へ escalate する。attempts が残る task と
  木の子の扱いは ADR 2026-12-15-reviewer-not-judged-no-worker-rerun の D1・D4 に合わせた）。(e) の除外の注記からこの箇条を指した。
  policy_version を 14 に上げた。config の `[cos.triage] policy_version` の既定も "14"。
- 2026-12-17（ADR 2026-12-16-objective-decision-loop D6、unit skills-v15）: §13（目的ごとの判断と起票の採否）を足し、§0 に v15 の要点、§2 に
  `objective_decided`・`objective_reevaluate` の照合の扱いと「運用者向けの task は起票しない」、§3 に判断済みの指紋の再送の答え方、§6 に
  `to = human` の必須欄（`objective_key`・`decide_now_reason`・`options[].consequence`・`deadline_at`・`on_no_answer`・`urgency`）と urgency の
  規則（Rust が決める）、§7 に日次の集約と即時を足した。§2 と §6 の「運用者向け task を起票」の文を `to = operator` の経路に替えた。
  C（ADR 2026-12-15-reviewer-not-judged-failure 付記 A5、policy 14）の §3 の文は消していない。policy_version を 15 に上げた。
  config の `[cos.triage] policy_version` の既定も "15"。本番 KB への取り込みは昇格の `promote.sh` が写す（昇格と config の書き換えは人）。
