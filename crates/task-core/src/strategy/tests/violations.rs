//! `returned_reason_next_run_all_violations_*`（task-core）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16
//! （pivot-fix8）D2 の後半の試験。
//!
//! 守る不変条件: 欠けた欄・型に無い欄・意味の誤りを持つ文書の 1 回の検査（`validate_document`）が、分かる違反を全部
//! path つきで返す。型の誤りの後も意味の検査（`CHECKS`）を走らせ、例の値に置き換えた path の下の違反は返さない。
//! 既存の試験で検出できない理由: `strategy_rewrite_detail_*` と `strategy_contract_*` の型の誤りの試験は違反 1 件の文書
//! しか見ない（`got.len() == 1` を確かめる）ので、serde の最初の誤りで止まる検査（実 LLM の 8 回目の s2 で
//! `evidence[0].kind` → `evidence[0].observed_at` → `actor.id` の 3 回の返し）を検出できない。

use super::*;

/// 文書を記録した run（s2 の書き手の run に当たる）。文書の `actor.id` はこれと違う。
const RECORDING_RUN: &str = "01M9RUN0000000000000000002";

/// s2 と同じ形の v2: 証拠 0 に型に無い欄 `kind` があり、`observed_at` が欠け、`actor.id` が記録した run と違う。
fn s2_shaped_v2() -> Vec<u8> {
    let mut v: Value = serde_json::from_str(V2_KEEPS).unwrap();
    let ev = v["evidence"][0].as_object_mut().unwrap();
    ev.insert("kind".into(), "measurement".into());
    ev.remove("observed_at");
    serde_json::to_vec_pretty(&v).unwrap()
}

fn s2_ctx(bytes: &[u8]) -> CheckContext {
    let mut ctx = ctx_for(bytes, Intent::Record);
    ctx.artifact.run_id = RECORDING_RUN.into();
    ctx
}

/// 1 回の検査が s2 の 3 件（型に無い欄・欠けた欄・意味の誤り）を path つきで全部返す。型の誤りは期待する型と例を持つ。
#[test]
fn returned_reason_next_run_all_violations_s2_document_returns_three_paths() {
    let bytes = s2_shaped_v2();
    let got = validate_document(&bytes, &s2_ctx(&bytes));
    let paths: Vec<(Rule, &str)> = got.iter().map(|x| (x.rule, x.path.as_str())).collect();
    assert_eq!(
        paths,
        vec![
            (Rule::Shape, "evidence[0].kind"),
            (Rule::Shape, "evidence[0].observed_at"),
            (Rule::Actor, "actor.id"),
        ],
        "{got:#?}"
    );
    assert!(
        got[0]
            .detail
            .contains("celeris.strategy/1 に無い欄なので消す"),
        "{got:?}"
    );
    assert!(
        got[1].detail.contains("missing field `observed_at`"),
        "{got:?}"
    );
    assert!(got[1].detail.contains("期待: RFC 3339 の文字列"), "{got:?}");
    assert!(
        got[2].detail.contains("成果物を記録した run と違う"),
        "{got:?}"
    );
}

/// 型の誤りを直した後に残る違反は、意味の検査の 1 件だけ（返した順に直せば 3 回でなく 1 回で揃う）。
#[test]
fn returned_reason_next_run_all_violations_fixing_shape_leaves_the_semantic_one() {
    let mut v: Value = serde_json::from_slice(&s2_shaped_v2()).unwrap();
    let ev = v["evidence"][0].as_object_mut().unwrap();
    ev.remove("kind");
    ev.insert("observed_at".into(), "2026-11-18T20:36:00Z".into());
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    let got = validate_document(&bytes, &s2_ctx(&bytes));
    let paths: Vec<&str> = got.iter().map(|x| x.path.as_str()).collect();
    assert_eq!(paths, vec!["actor.id"], "{got:#?}");
}

/// 例の値に置き換えた path の下の意味の違反は返さない。根の欄の欠け（`Rule::Required`）・入れ子の欄の欠け・型の誤りが
/// 同じ文書に並んでも 1 回で全部返る。
#[test]
fn returned_reason_next_run_all_violations_replaced_paths_hide_example_violations() {
    let bytes = mutate(|v| {
        v.as_object_mut().unwrap().remove("acl");
        v["evidence"][2]["stance"] = "maybe".into();
        v["candidates"][1]["rejected_by"] = "ev-a-refute".into();
        v["hypotheses"][0]
            .as_object_mut()
            .unwrap()
            .remove("statement");
    });
    let got = check(&bytes, Intent::Record);
    let paths: BTreeSet<(Rule, &str)> = got.iter().map(|x| (x.rule, x.path.as_str())).collect();
    assert_eq!(
        paths,
        BTreeSet::from([
            (Rule::Required, "acl"),
            (Rule::Shape, "candidates[1].rejected_by"),
            (Rule::Shape, "evidence[2].stance"),
            (Rule::Shape, "hypotheses[0].statement"),
        ]),
        "{got:#?}"
    );
}

/// 同じ証拠の要素で serde の必須の欄（`observed_at`）と意味の検査だけが見る欄（`source`・`references`）が一緒に欠けても、
/// 1 回の検査で 3 件とも返る。出典の欠けは置き換えた欄 `observed_at` の例の値を読まないので、要素の下でも隠さない。
/// 既存の試験で検出できない理由: 上の試験は違反ごとに別の要素を欠かし、stub の knob `returned-reasons` も意味の検査の欄を
/// 別々の要素で欠かすので、要素の下を全部隠す `hidden_by` が出典の欠けを次の返しに回すことを検出できない。
#[test]
fn returned_reason_next_run_all_violations_same_element_serde_and_source_missing() {
    let mut v: Value = serde_json::from_str(V2_KEEPS).unwrap();
    let ev = v["evidence"][0].as_object_mut().unwrap();
    for field in ["observed_at", "source", "references"] {
        ev.remove(field);
    }
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    let got = validate_document(&bytes, &s2_ctx(&bytes));
    let ev0: BTreeSet<(Rule, &str)> = got
        .iter()
        .filter(|x| x.path.starts_with("evidence[0]"))
        .map(|x| (x.rule, x.path.as_str()))
        .collect();
    assert_eq!(
        ev0,
        BTreeSet::from([
            (Rule::Shape, "evidence[0].observed_at"),
            (Rule::SourceMissing, "evidence[0].references"),
            (Rule::SourceMissing, "evidence[0].source"),
        ]),
        "{got:#?}"
    );
}

/// 実行の意図（CoS の `task.create` の gate）は型の誤りを 1 回で全部返し、意味の検査は走らせない。gate は文脈（鎖・参照・
/// 承認）を型にそのまま合う文書からだけ組むので、空の文脈で走らせると「参照が引けない」「承認が無い」のような、文書の
/// 誤りでない違反が並ぶ。
#[test]
fn returned_reason_next_run_all_violations_execute_returns_only_the_shape_ones() {
    let bytes = s2_shaped_v2();
    let mut ctx = s2_ctx(&bytes);
    ctx.intent = Intent::Execute;
    ctx.chain.clear();
    ctx.references.clear();
    ctx.approval = None;
    let got = validate_document(&bytes, &ctx);
    let paths: Vec<(Rule, &str)> = got.iter().map(|x| (x.rule, x.path.as_str())).collect();
    assert_eq!(
        paths,
        vec![
            (Rule::Shape, "evidence[0].kind"),
            (Rule::Shape, "evidence[0].observed_at"),
        ],
        "{got:#?}"
    );
}

/// 表の正しい例はどれも JSON として読め、置き換えの値になる（例を値に読めない行があると繰り返しが止まる）。
#[test]
fn returned_reason_next_run_all_violations_hint_examples_parse() {
    for path in super::super::hint::paths() {
        assert!(
            super::super::hint::example_value(path).is_some(),
            "example of {path} is not a JSON value"
        );
    }
}
