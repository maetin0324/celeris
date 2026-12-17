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

/// 書き手の文書の記録の文脈（dispatcher の承認の要求の検査と `celerisctl strategy check` と同じ組み方: [`record_context`] に、
/// 検査が見る文書（[`document_as_checked`]）から引いた鎖と参照を足す）。`status` は参照を引いた結果。
fn recorded_ctx(bytes: &[u8], status: impl Fn(&Reference) -> RefStatus) -> CheckContext {
    let doc = document_as_checked(bytes).unwrap();
    let sha256 = sha(bytes);
    let mut ctx = record_context(
        P,
        &sha256_hex(REQUEST),
        Some(3),
        ArtifactFacts {
            name: artifact_name(&doc.strategy_id, doc.version),
            sha256: sha256.clone(),
            run_id: doc.actor.id.clone(),
        },
        vec![sha256],
        None,
    );
    ctx.chain = previous_versions(&doc, &mut |p| {
        (p.sha256 == sha(V1.as_bytes())).then(|| (Some(P.to_string()), V1.as_bytes().to_vec()))
    });
    ctx.references = lookup_references(&doc, &mut |r| status(r));
    ctx
}

/// 違反の（規則、path）の組。
fn rule_paths(got: &[Violation]) -> BTreeSet<(Rule, &str)> {
    got.iter().map(|x| (x.rule, x.path.as_str())).collect()
}

/// 同じ証拠の要素で serde の必須の欄（`observed_at`）が欠け、参照の 1 つが別の案件の成果物（`Rule::OtherProject`）、1 つが
/// 引いた後に編集された chat の発言（`Rule::Stale`）、出典（`source`）が欠けても、1 回の検査で 4 件とも返る。参照の規則は
/// 参照の要素だけを読み、置き換えた欄 `observed_at` の例の値を読まないので、証拠の要素の下でも隠さない。
/// 既存の試験で検出できない理由: 上の試験が同じ要素に並べるのは出典の欠け（`Rule::SourceMissing`）だけで、別の案件・編集
/// された発言の試験（`strategy_contract_*`）は型の誤りの無い文書しか見ないので、要素の下を隠すことを検出できない。
#[test]
fn returned_reason_next_run_same_element_serde_stale_and_other_project() {
    let mut v: Value = serde_json::from_str(V2_KEEPS).unwrap();
    let ev = v["evidence"][0].as_object_mut().unwrap();
    for field in ["observed_at", "source"] {
        ev.remove(field);
    }
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    let ctx = recorded_ctx(&bytes, |r| match r {
        Reference::Artifact { .. } => RefStatus::Found {
            project_id: Some(OTHER.into()),
        },
        Reference::Chat(c) => match cited_now(c, Some(P)) {
            RefStatus::Cited(m) => RefStatus::Cited(CitedMessage {
                revision: m.revision + 1,
                ..m
            }),
            other => other,
        },
        _ => RefStatus::Found {
            project_id: Some(P.into()),
        },
    });
    let got = validate_document(&bytes, &ctx);
    assert_eq!(
        rule_paths(&got),
        BTreeSet::from([
            (Rule::Shape, "evidence[0].observed_at"),
            (Rule::SourceMissing, "evidence[0].source"),
            (Rule::OtherProject, "evidence[0].references[0]"),
            (Rule::Stale, "evidence[0].references[2]"),
        ]),
        "{got:#?}"
    );
}

/// 同じ要素の他の欄を読む規則の、例の値への違反は返さない。候補 0 の `state` の例 `rejected` は `rejected_by` の件数
/// （`Rule::Limit`）と `selected`（`Rule::RevisitRejected`）の判定を変え、仮説 0 の `id` の例は `evidence`（`Rule::Shape`）と
/// `confidence`（`Rule::UnsupportedClaim`）の判定を変える。既存の試験で検出できない理由: 候補の `state` を欠かす試験
/// （`strategy_review_contract_missing_fields_rejected`）の候補は選ばれておらず、仮説の `id` を欠かす試験は無いので、
/// `Rule::Limit` のほかの 3 規則を置き換えた欄だけに狭める誤りを検出できない。
#[test]
fn returned_reason_next_run_all_violations_rules_reading_the_element_stay_hidden() {
    let found = |_: &Reference| RefStatus::Found {
        project_id: Some(P.into()),
    };
    let mut v: Value = serde_json::from_str(V2_KEEPS).unwrap();
    v["candidates"][0].as_object_mut().unwrap().remove("state");
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    let got = validate_document(&bytes, &recorded_ctx(&bytes, found));
    let candidate: Vec<_> = rule_paths(&got)
        .into_iter()
        .filter(|(_, p)| p.starts_with("candidates"))
        .collect();
    assert_eq!(
        candidate,
        vec![(Rule::Shape, "candidates[0].state")],
        "{got:#?}"
    );

    // 仮説 0 の id は例と違う `h-few-edges` だった（証拠 0 がその id を指す）。`id` を欠かすと例の id を指す証拠は無い。
    let mut v: Value = serde_json::from_str(V2_KEEPS).unwrap();
    v["evidence"][0]["hypothesis"] = "h-few-edges".into();
    v["hypotheses"][0]["confidence"] = "confirmed".into();
    v["hypotheses"][0].as_object_mut().unwrap().remove("id");
    let bytes = serde_json::to_vec_pretty(&v).unwrap();
    let got = validate_document(&bytes, &recorded_ctx(&bytes, found));
    let hypothesis: Vec<_> = rule_paths(&got)
        .into_iter()
        .filter(|(_, p)| p.starts_with("hypotheses[0]"))
        .collect();
    assert_eq!(
        hypothesis,
        vec![(Rule::Shape, "hypotheses[0].id")],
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
