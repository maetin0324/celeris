//! ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（pivot-fix3）D1 の再現（unit repro-ctl、接頭辞 `strategy_next_replan_`）。
//!
//! 実 LLM の C11 new の試行 1（seed 1）で、規則 `pc/review-failed/strategy-replan` の依頼を受けた CoS は、受信箱の root の
//! 失敗の件（やり直す・開き直す・諦める）に人が答えていないとして戦略の次の版を書かず、brief だけ更新して待った。controller は
//! failed の root を再試行せず、承認済みの次の版で次の root を起票する（付記 2026-12-09（unit pivot-rule）(3)）ので、失敗の件の
//! 回答は次の版の起票の条件ではない。D1 は、規則 9b の依頼の文（replan の question）と wait の note に、失敗の件の回答を
//! 待たずに次の版を起票すること・人の判断は決定 `strategy-approve-v<n>` で受けることを書くと決めた。
//!
//! この試験は [`Pilot`]（一時 DB・本物の dispatcher の controller の tick・control-ts の `buildBundle` で作った本物の TS bundle・
//! 仮想時刻）と `strategy_pivot` の helper（[`Pilot::e2e_checked`]・[`Pilot::approved_v1`]・[`Pilot::fail_by_review`] など）で、
//! 戦略 v1 の root を決定的 check の不合格で failed にし、規則 9b が出す replan と wait を本物の判断の記録から読む。LLM は 0。
//! 本番の DB・config・daemon に触れない。
//!
//! 置き場: `Pilot` は `long_horizon_pilot` の private な型で、helper は `strategy_pivot` の private な method なので、この module は
//! `tests/mod.rs` でなく `goal_loop_impl_e2e_strategy_pivot.rs` の下に `#[path]` で置く（`strategy_pivot`・`worker_fail` と同じ形）。
//! `tests/mod.rs` に置くと 3 つの file の型と method の可視性を広げることになる。
//!
//! 守る不変条件（付記 pivot-fix3 D1）: 規則 `pc/review-failed/strategy-replan` の replan の question（と、それを写した CoS 入力の
//! 文）と、`pc/review-failed/strategy-replan/waiting` の wait の note（control-ts が 256 文字で切った後の、判断の記録に残った文）の
//! どちらも「回答を待たず」と `strategy-approve-v<n>`（ここでは v1 の次の `strategy-approve-v2`）を含む。
//!
//! 既存の試験では検出できない理由: 既存の試験は規則 9b の規則の名前・順・key・refs・reason_code を確かめ、文面は今の文を
//! 期待値に固定している。`goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` は question に
//! root・版・候補・分類・「戦略の次の版」の語があることと、note が今の文の全文に一致することを見る。control-ts の
//! `goal_loop_strategy_root_pivot_review_failed_waits_then_launches_next_version` は手で組んだ snapshot で question と note の
//! 全文の一致を見る。どちらも失敗の件を待たないこと・承認の決定の key を書いているかを確かめないので、試行 1 の CoS が読んだ
//! 文の欠けを検出しない（今の文を期待値にしているので、欠けたままで通る）。
//!
//! 本物の TS bundle: [`Pilot`] は `CELERIS_SCRIPT_BUNDLE_DIR` が無いと skip する（`real_ts`）。skip した再現は何も示さないので、
//! この試験は env が無ければ（WU の check の素の `cargo nextest run`）[`bundle_dir_for_this_process`] が control-ts の source から
//! `buildBundle`（`scripts/build-bundle.mjs`。`test-affected.sh` と celeris の `support/script_compare.rs` と同じ入口）で一時 dir に
//! 作って env に入れる。env があれば（`test-affected.sh`・`test-long-horizon-pilot.sh`）それを使う。

use super::*;

/// [`Pilot`] の本物の TS bundle の dir をこの process の `CELERIS_SCRIPT_BUNDLE_DIR` に入れる。既に env があれば何もしない
/// （`None`）。無ければ control-ts の source から `buildBundle` で一時 dir に作り、その dir（drop で消える）を返す。node か
/// control-ts の `node_modules` が無ければ落ちる（WU の check は先に `pnpm install --offline` を流す）。
pub(super) fn bundle_dir_for_this_process() -> Option<tempfile::TempDir> {
    const KEY: &str = "CELERIS_SCRIPT_BUNDLE_DIR";
    if std::env::var_os(KEY).is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let control_ts = repo_root().join("control-ts");
    let out = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("node")
        .args([
            "--input-type=module",
            "-e",
            "const { buildBundle } = await import(process.env.CELERIS_BUILD_BUNDLE);\n\
             await buildBundle({ outDir: process.env.CELERIS_BUILD_BUNDLE_OUT });",
        ])
        .env(
            "CELERIS_BUILD_BUNDLE",
            format!(
                "file://{}",
                control_ts.join("scripts/build-bundle.mjs").display()
            ),
        )
        .env("CELERIS_BUILD_BUNDLE_OUT", out.path())
        .current_dir(&control_ts)
        .output()
        .expect("run node to build the control-ts bundle");
    assert!(
        output.status.success() && out.path().join("manifest.json").is_file(),
        "build-bundle.mjs failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    // SAFETY: nextest（この repo の試験の runner。`.config/nextest.toml`）は試験ごとに別の process で走らせるので、この
    // process で env を読み書きする他の thread は無い。
    unsafe { std::env::set_var(KEY, out.path()) };
    Some(out)
}

/// 付記 pivot-fix3 D1: v1 の root が review で不合格（failed、`review_failed`・分類 `worker_bug`）になった後の規則 9b の
/// replan の question・CoS 入力の文・wait の note（256 文字で切った後）が、受信箱の root の失敗の件の回答を待たないこと
/// （「回答を待たず」）と人の承認の決定 `strategy-approve-v2` を書いている。
#[tokio::test]
async fn strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item() {
    let test = "strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item";
    let _bundle = bundle_dir_for_this_process();
    let input = exp_b_group("unmet-a9-c08");
    let mut p = Pilot::e2e_checked(test, &input).expect("the TS bundle dir is set");

    // 1. 承認済みの戦略 v1（selected A）と、controller が起票した試行 1 の root。
    let s1 = p.approved_v1().await;
    p.run_until(p.secs() + HOUR);
    let roots = p.controller_roots(s1.doc.id);
    assert_eq!(roots.len(), 1, "{:?}", p.rules());
    let root = roots[0].clone();

    // 2. 本物の review で決定的 check が落ち、repair を使い切って failed。
    p.fail_by_review(&root).await;
    p.external(&format!("failed-{}", root.id));

    // 3. 規則 9b は CoS に次の版を 1 回頼み（`pc/review-failed/strategy-replan`）、その後は待つ
    //    （`pc/review-failed/strategy-replan/waiting`）。判断の形は既存の試験が見るので、ここでは件数だけ確かめて文を取る。
    let before = p.decisions().len();
    p.run_until(p.secs() + 6 * HOUR);
    let after = p.decisions_after(before);
    let rules: Vec<String> = after.iter().map(|(_, r, _)| r.clone()).collect();
    let replans: Vec<&Value> = after
        .iter()
        .filter(|(_, r, _)| r == "pc/review-failed/strategy-replan")
        .map(|(_, _, v)| v)
        .collect();
    assert_eq!(replans.len(), 1, "{rules:?}");
    let question = action_of(replans[0], "replan").unwrap()["question"]
        .as_str()
        .unwrap()
        .to_owned();
    let cos_inputs = p.cos_input_texts();
    assert_eq!(cos_inputs.len(), 1, "{:?}", p.cos_inputs());
    let notes: Vec<String> = after
        .iter()
        .filter(|(_, r, _)| r == "pc/review-failed/strategy-replan/waiting")
        .map(|(_, _, v)| {
            let a = &v["proposal"]["action"];
            assert_eq!(a["kind"], "wait", "{v}");
            a["waiting_on"][0]["note"].as_str().unwrap().to_owned()
        })
        .collect();
    assert!(!notes.is_empty(), "{rules:?}");

    // 4. 文の検査。note は control-ts が 256 文字で切った後の文（判断の記録に残った文）で調べる。欠けは全部集めてから 1 回で
    //    落とす（question と note の両方の欠けが失敗の出力に出る）。
    let mut texts: Vec<(String, String)> = vec![
        ("replan question".into(), question.clone()),
        ("CoS input".into(), cos_inputs[0].clone()),
    ];
    for (i, note) in notes.iter().enumerate() {
        assert!(note.chars().count() <= 256, "wait note {i}: {note}");
        texts.push((format!("wait note {i}"), note.clone()));
    }
    let missing: Vec<String> = texts
        .iter()
        .flat_map(|(what, text)| {
            ["回答を待たず", "strategy-approve-v2"]
                .into_iter()
                .filter(|part| !text.contains(part))
                .map(move |part| format!("{what} lacks 「{part}」: {text}"))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "rule 9b must tell the CoS not to wait for the answer to root {}'s failure item and to take the human's \
         judgment as decision strategy-approve-v2 (pivot-fix3 D1):\n{}",
        root.id,
        missing.join("\n")
    );
}
