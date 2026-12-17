use super::*;

fn opt(key: &str) -> DecisionOption {
    DecisionOption {
        key: key.into(),
        label: format!("label {key}"),
        consequence: None,
    }
}

pub(crate) fn spec(key: &str, needed_before: &[&str]) -> DecisionSpec {
    DecisionSpec {
        key: key.into(),
        question: format!("question {key}?"),
        options: vec![opt("a"), opt("b")],
        recommended: "a".into(),
        cost_of_reversal: CostOfReversal::Medium,
        cost_note: None,
        needed_before: needed_before.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn shape_accepts_a_well_formed_decision() {
    assert!(validate_shape(&spec("h1", &["p2"])).is_empty());
}

#[test]
fn shape_rejects_bad_options_recommended_and_missing_needed_before() {
    let mut s = spec("H1", &[]);
    s.options = vec![opt("a")];
    s.recommended = "zzz".into();
    let errs = validate_shape(&s);
    assert!(
        errs.iter()
            .any(|e| matches!(e, DecisionShapeError::InvalidKey { .. }))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, DecisionShapeError::OptionCount { count: 1, .. }))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, DecisionShapeError::UnknownRecommended { .. }))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, DecisionShapeError::NoNeededBefore { .. }))
    );

    let mut six = spec("h2", &["x"]);
    six.options = (0..6).map(|i| opt(&format!("o{i}"))).collect();
    six.recommended = "o0".into();
    assert!(matches!(
        validate_shape(&six).as_slice(),
        [DecisionShapeError::OptionCount { count: 6, .. }]
    ));

    let mut dup = spec("h3", &["x"]);
    dup.options = vec![opt("a"), opt("a")];
    assert!(matches!(
        validate_shape(&dup).as_slice(),
        [DecisionShapeError::DuplicateOptionKey { .. }]
    ));
}

/// 回答・取り下げの畳み込み（store と replay が同じ関数を通る）。
#[test]
fn row_folds_answer_and_withdrawal() {
    let root = TaskId::new();
    let req = DecisionRequest {
        id: "01D".into(),
        key: "h1".into(),
        kind: DecisionKind::Choice,
        question: "q".into(),
        options: vec![opt("a"), opt("b")],
        recommended: "a".into(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec!["p2".into()],
        path: vec![DecisionPathEntry {
            task_id: root,
            title: "root".into(),
            stage: Some("phase-2".into()),
            unit: None,
        }],
        raised_by: DecisionRaisedBy {
            task_id: root,
            run_id: None,
            origin: DecisionOrigin::Planner,
        },
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    };
    let mut row = DecisionRow::from_request(root, &req, "t0");
    assert_eq!(row.root_id, root);
    assert_eq!(row.status, DecisionStatus::Open);
    row.apply_answer("b", Some("n"), "human", "t1");
    assert_eq!(row.status, DecisionStatus::Answered);
    assert_eq!(row.answered_at.as_deref(), Some("t1"));
    assert_eq!(
        row.request.answer.as_ref().map(|a| a.option.as_str()),
        Some("b")
    );
    row.apply_withdrawal("superseded");
    assert_eq!(row.status, DecisionStatus::Withdrawn);
    assert_eq!(row.request.withdrawn_reason.as_deref(), Some("superseded"));
}

fn request(kind: DecisionKind, options: &[&str], recommended: &str) -> DecisionRequest {
    DecisionRequest {
        id: "01D".into(),
        key: "h1".into(),
        kind,
        question: "which backend".into(),
        options: options.iter().map(|k| opt(k)).collect(),
        recommended: recommended.into(),
        cost_of_reversal: CostOfReversal::Low,
        cost_note: None,
        needed_before: vec!["p2".into()],
        path: Vec::new(),
        raised_by: DecisionRaisedBy {
            task_id: TaskId::new(),
            run_id: None,
            origin: DecisionOrigin::Planner,
        },
        status: DecisionStatus::Open,
        answer: None,
        withdrawn_reason: None,
    }
}

/// 最後の回答の唯一の照会（`DecisionRow::last_answer`）は、畳み込んだ最後の `DecisionAnswered` を返す。revise の回答で
/// 上書きされ、取り下げの後も残る。`DecisionRecord::from_row` は同じ値を持つ。戦略の承認・概要の O2・publish の署名は
/// event を走査せずにこの行を読むので、行と最後の event が食い違わないことをここで固定する（既存の
/// `row_folds_answer_and_withdrawal` は 1 回目の回答の option しか見ず、主体・revise・取り下げの後を見ない）。
#[test]
fn row_last_answer_is_the_latest_answer_and_survives_withdrawal() {
    let mut row = DecisionRow::from_request(
        TaskId::new(),
        &request(DecisionKind::Choice, &["a", "b"], "a"),
        "t0",
    );
    assert_eq!(row.last_answer(), None);
    row.apply_answer("a", None, "human:alice", "t1");
    row.apply_answer("b", Some("revised"), "human:bob", "t2");
    let latest = Some(("b".to_string(), "human:bob".to_string()));
    assert_eq!(row.last_answer(), latest);
    assert_eq!(DecisionRecord::from_row(&row).last_answer, latest);
    row.apply_withdrawal("superseded");
    assert_eq!(row.last_answer(), latest);
    let record = DecisionRecord::from_row(&row);
    assert_eq!(
        (record.key.as_str(), record.question.as_str(), record.status),
        ("h1", "which backend", DecisionStatus::Withdrawn)
    );
}

/// R3a: 選択肢 → 効き目の表（ADR-0079 付記 R3a の表と同じ）。
#[test]
fn answer_effect_table() {
    use DecisionEffect::*;
    use DecisionKind::*;
    let table = [
        (Choice, "anything", Resume),
        (Choice, FREE_TEXT_OPTION, Resume),
        (Choice, "replan", Resume),
        (LeafTooLarge, "run-as-leaf", Resume),
        (LeafTooLarge, "replan", Replan),
        (LeafTooLarge, "withdraw", Withdraw),
        (Limit, "raise-once", RaiseOnce),
        (Limit, "replan", Replan),
        (Limit, "withdraw", Withdraw),
        (PlanInvalid, "replan", Replan),
        (PlanInvalid, "human-plan", Replan),
        (PlanInvalid, "atomic", Atomic),
        (PlanInvalid, "cancel", Withdraw),
        (PlanInvalid, "withdraw", Withdraw),
    ];
    for (kind, option, effect) in table {
        assert_eq!(answer_effect(kind, option), effect, "{kind:?} {option}");
    }
}

/// R3a: 回答の検証（選択肢の中・自由記述は choice で note があるときだけ・note の長さ）。
#[test]
fn validate_answer_checks_options_free_text_and_note() {
    let choice = request(DecisionKind::Choice, &["a", "b"], "a");
    assert_eq!(validate_answer(&choice, Some("b"), None).unwrap(), "b");
    assert!(matches!(
        validate_answer(&choice, Some("zzz"), None),
        Err(AnswerError::UnknownOption { .. })
    ));
    assert_eq!(
        validate_answer(&choice, None, Some("use the org vault")).unwrap(),
        FREE_TEXT_OPTION
    );
    assert!(matches!(
        validate_answer(&choice, None, Some("  ")),
        Err(AnswerError::OptionRequired { .. })
    ));
    let limit = request(DecisionKind::Limit, &["raise-once", "replan"], "replan");
    assert!(matches!(
        validate_answer(&limit, None, Some("free text")),
        Err(AnswerError::OptionRequired { .. })
    ));
    let long = "x".repeat(ANSWER_NOTE_MAX_CHARS + 1);
    assert!(matches!(
        validate_answer(&choice, Some("a"), Some(&long)),
        Err(AnswerError::NoteTooLong { .. })
    ));
}

/// R3a: 注入の固定の書式（子の objective と leaf の前置きが共有する 1 行）。
#[test]
fn answer_line_is_the_fixed_format() {
    let mut r = request(DecisionKind::Choice, &["a", "b"], "a");
    assert_eq!(answer_line(&r), None);
    r.answer = Some(DecisionAnswer {
        option: "b".into(),
        note: Some(" trial first ".into()),
        by: "human".into(),
    });
    assert_eq!(
        answer_line(&r).unwrap(),
        "- h1 which backend: label b（推奨と異なる） — trial first"
    );
    r.answer = Some(DecisionAnswer {
        option: "a".into(),
        note: None,
        by: "human".into(),
    });
    assert_eq!(
        answer_line(&r).unwrap(),
        "- h1 which backend: label a（推奨どおり）"
    );
    r.answer = Some(DecisionAnswer {
        option: FREE_TEXT_OPTION.into(),
        note: Some("neither".into()),
        by: "human".into(),
    });
    assert_eq!(
        answer_line(&r).unwrap(),
        "- h1 which backend: 自由記述（推奨と異なる） — neither"
    );
}

fn raw(key: &str, needed_before: &[&str]) -> serde_json::Value {
    serde_json::to_value(spec(key, needed_before)).unwrap()
}

/// `result.json` の `decisions` の欄（要素の配列）。
fn field(items: &[serde_json::Value]) -> serde_json::Value {
    serde_json::Value::Array(items.to_vec())
}

/// R3a: worker の決定の検証（形・指す先・key の重複・`self` の書き換え）。
#[test]
fn worker_decisions_are_validated_and_self_is_resolved() {
    let units: BTreeSet<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
    let stages: BTreeSet<String> = ["s1"].iter().map(|s| s.to_string()).collect();
    let taken: BTreeMap<String, String> = [("h0".to_string(), "question h0?".to_string())].into();
    let items = vec![
        raw("w1", &["self"]),
        raw("w2", &["b", "stage:s1"]),
        raw("w3", &["nope"]),
        raw("h0", &["b"]),
        serde_json::json!({"key": "w5", "question": "q"}),
        raw("w1", &["b"]),
    ];
    let batch = prepare_worker_decisions(
        &field(&items),
        Some("a"),
        &units,
        &stages,
        &taken,
        &BTreeSet::new(),
        8,
    );
    assert_eq!(
        batch
            .accepted
            .iter()
            .map(|d| (d.key.as_str(), d.needed_before.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("w1", vec!["a".to_string()]),
            ("w2", vec!["b".to_string(), "stage:s1".to_string()]),
        ]
    );
    assert_eq!(batch.rejected.len(), 4, "{:?}", batch.rejected);
    assert!(batch.bundled.is_empty());
    // atomic の run: `self` のまま。unit は指せない。
    let atomic = prepare_worker_decisions(
        &field(&[raw("w1", &["self"]), raw("w2", &["a"])]),
        None,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        8,
    );
    assert_eq!(atomic.accepted.len(), 1);
    assert_eq!(atomic.accepted[0].needed_before, vec!["self".to_string()]);
    // 欄の取り出し: 要求が無い（欄が無い・`null`・空の配列・JSON でない）なら `None`、配列はそのまま（要素は 1 件）。
    // 配列でない欄の扱いは `decision_fail_closed_non_array_decisions_become_one_rejected_decision` が確かめる。
    for text in [
        r#"{"summary":"s"}"#,
        r#"{"decisions":null}"#,
        r#"{"decisions":[]}"#,
        "not json",
    ] {
        assert_eq!(worker_decisions_from_json(text), None, "{text}");
    }
    assert_eq!(
        worker_decisions_from_json(r#"{"decisions":[{"key":"x"}]}"#),
        Some(serde_json::json!([{"key": "x"}]))
    );
}

/// R3a: 上限を超えた worker の決定は 1 件に束ねる（先頭 cap − 1 件は残す）。
#[test]
fn worker_decisions_beyond_the_cap_are_bundled() {
    let units: BTreeSet<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    let taken: BTreeMap<String, String> = [(BUNDLE_KEY.to_string(), "q".to_string())].into();
    let mut high = spec("w3", &["c"]);
    high.cost_of_reversal = CostOfReversal::High;
    let items = vec![
        raw("w1", &["a"]),
        raw("w2", &["b"]),
        serde_json::to_value(high).unwrap(),
        raw("w4", &["a"]),
    ];
    let batch = prepare_worker_decisions(
        &field(&items),
        None,
        &units,
        &BTreeSet::new(),
        &taken,
        &BTreeSet::new(),
        2,
    );
    assert_eq!(batch.accepted.len(), 2);
    assert_eq!(batch.accepted[0].key, "w1");
    let bundle = &batch.accepted[1];
    assert_eq!(bundle.key, "bundle-2", "the plain key is taken");
    assert_eq!(batch.bundled, vec!["w2", "w3", "w4"]);
    assert_eq!(bundle.needed_before, vec!["b", "c", "a"]);
    assert_eq!(bundle.cost_of_reversal, CostOfReversal::High);
    assert!(
        bundle.question.contains("question w3?"),
        "{}",
        bundle.question
    );
    assert!(validate_shape(bundle).is_empty());
    // cap 0 でも 1 件には束ねる。cap 1 なら全部が 1 件の束になる。
    let zero = prepare_worker_decisions(
        &field(&items[..2]),
        None,
        &units,
        &BTreeSet::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        0,
    );
    assert_eq!(zero.accepted.len(), 1);
    assert_eq!(zero.accepted[0].key, BUNDLE_KEY);
    let one_over = prepare_worker_decisions(
        &field(&items[..2]),
        None,
        &units,
        &BTreeSet::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        1,
    );
    assert_eq!(
        one_over
            .accepted
            .iter()
            .map(|d| d.key.as_str())
            .collect::<Vec<_>>(),
        vec![BUNDLE_KEY]
    );
}

/// ADR 2026-11-18-rejected-worker-decisions-reach-human D1・D3: 受け付けなかった要求は 1 件の決定 `rejected` に
/// まとまり、`needed_before` は要求を出した仕事（leaf の key / atomic なら `self`）。本番の事象と同じく integrate の
/// unit 名（`needed_before: ["integrate-s1"]`）を指した要求、形の誤り・読めない要素・問いの違う key の重複が入り、
/// 問いが同じ key の重複（読み直し）は入らない。同じ問いのまとめが記録済みなら出し直さない。守る不変条件は
/// 「受け付けなかった要求が人に届く決定になる」こと。既存の 2 試験は `rejected` の数しか見ないので、これを検出できない。
#[test]
fn rejected_worker_decisions_become_one_self_decision() {
    // 計画の unit（Integrate の unit は呼び出し側が除く）と段階。
    let units: BTreeSet<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
    let stages: BTreeSet<String> = ["s1"].iter().map(|s| s.to_string()).collect();
    let taken: BTreeMap<String, String> = [
        ("h0".to_string(), "question h0?".to_string()),
        ("h1".to_string(), "an older question".to_string()),
        (REJECTED_KEY.to_string(), "an older summary".to_string()),
    ]
    .into();
    let mut high = spec("w2", &["b"]);
    high.options = vec![opt("a")];
    high.cost_of_reversal = CostOfReversal::High;
    let items = vec![
        raw("ok", &["b"]),
        raw("trim", &["integrate-s1"]),
        serde_json::to_value(high).unwrap(),
        serde_json::json!({"key": "w5", "question": "q5"}),
        raw("h0", &["b"]),
        raw("h1", &["b"]),
    ];
    let batch = prepare_worker_decisions(
        &field(&items),
        Some("a"),
        &units,
        &stages,
        &taken,
        &BTreeSet::new(),
        8,
    );
    assert_eq!(
        batch
            .accepted
            .iter()
            .map(|d| d.key.as_str())
            .collect::<Vec<_>>(),
        vec!["ok"]
    );
    assert_eq!(batch.rejected.len(), 5, "{:?}", batch.rejected);
    let e = batch
        .escalated
        .as_ref()
        .expect("the rejected ones reach a human");
    assert_eq!(e.key, "rejected-2", "the plain key is taken");
    assert_eq!(
        e.needed_before,
        vec!["a".to_string()],
        "holds the leaf itself"
    );
    assert_eq!(e.cost_of_reversal, CostOfReversal::High);
    assert!(validate_shape(e).is_empty(), "{:?}", validate_shape(e));
    assert_eq!(
        batch.recorded().map(|d| d.key.as_str()).collect::<Vec<_>>(),
        vec!["ok", "rejected-2"]
    );
    for needle in [
        "決定の要求 4 件",
        "1) trim question trim?（選択肢: a=label a / b=label b。推奨: label a）",
        r#"needed_before names an unknown unit "integrate-s1""#,
        "2) w2 question w2?",
        "3) #4 w5 q5。受け付けなかった理由: decision #4:",
        "4) h1 question h1?",
    ] {
        assert!(e.question.contains(needle), "{needle:?} in {}", e.question);
    }
    assert!(
        !e.question.contains("h0 question h0?"),
        "the same key with the same question is a re-read: {}",
        e.question
    );
    assert_eq!(
        e.cost_note.as_deref(),
        Some("受け付けなかった決定: trim, w2, #4, h1")
    );
    // atomic の run: `self` のまま。
    let atomic = prepare_worker_decisions(
        &field(&items[1..2]),
        None,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeMap::new(),
        &BTreeSet::new(),
        8,
    );
    let ae = atomic.escalated.expect("atomic run");
    assert_eq!(ae.key, REJECTED_KEY);
    assert_eq!(ae.needed_before, vec![NEEDED_BEFORE_SELF.to_string()]);
    assert_eq!(ae.cost_of_reversal, CostOfReversal::Medium);
    // 同じ問いのまとめが記録済み（古い `result.json` の読み直し）なら出し直さない。
    let recorded: BTreeMap<String, String> = [(ae.key.clone(), ae.question.clone())].into();
    let again = prepare_worker_decisions(
        &field(&items[1..2]),
        None,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &recorded,
        &BTreeSet::new(),
        8,
    );
    assert_eq!(again.rejected.len(), 1);
    assert!(again.escalated.is_none());
    // 拒否が無ければ（受け付けた・束ねただけなら）まとめは無い。
    let clean = prepare_worker_decisions(
        &field(&items[..1]),
        Some("a"),
        &units,
        &stages,
        &taken,
        &BTreeSet::new(),
        0,
    );
    assert!(clean.escalated.is_none());
    assert!(clean.rejected.is_empty());
}

/// worker の `result.json` の本文から、dispatcher（`Dispatcher::worker_decisions`）と同じ順で決定の batch を作る:
/// `decisions` の欄を取り出し、計画の unit `a` を指せる leaf（`self_key`）として検証する。
fn batch_from_result(text: &str, self_key: Option<&str>) -> WorkerDecisionBatch {
    let units: BTreeSet<String> = ["a"].iter().map(|s| s.to_string()).collect();
    match worker_decisions_from_json(text) {
        Some(field) => prepare_worker_decisions(
            &field,
            self_key,
            &units,
            &BTreeSet::new(),
            &BTreeMap::new(),
            &BTreeSet::new(),
            8,
        ),
        // dispatcher は要求の無い本文で `None` を返す（何も記録しない）。
        None => WorkerDecisionBatch::default(),
    }
}

/// ADR 2026-11-21-worker-decisions-fail-closed D2: `decisions` の欄が配列でない（object・文字列・数・真偽値）
/// `result.json` は、受け付けなかった要求 1 件（位置 `#field`）のまとめ `rejected` になる。守る不変条件は I1（`null`
/// でも空の配列でもない欄があれば決定が 1 件以上できる）・I2（`needed_before` は要求を出した仕事: leaf の key、
/// atomic なら `self`）・I4（決定 1 件の形の object でも受け付けない）・I3（欄が無い・`null`・空の配列・JSON でない
/// 本文は何も作らない）。既存の `worker_decisions_are_validated_and_self_is_resolved`・
/// `rejected_worker_decisions_become_one_self_decision` は配列しか渡さず、`worker_decisions_from_json` の確かめも
/// 欄が無いときと配列のときだけなので、配列でない欄が空になって要求が消えることを検出できない。
#[test]
fn decision_fail_closed_non_array_decisions_become_one_rejected_decision() {
    let one = raw("w1", &["self"]).to_string();
    for (field, ty) in [
        (one.as_str(), "object"),
        (r#""pick a vault""#, "string"),
        ("3", "number"),
        ("true", "boolean"),
    ] {
        let text = format!(r#"{{"summary":"s","decisions":{field}}}"#);
        for (self_key, target) in [(Some("a"), "a"), (None, NEEDED_BEFORE_SELF)] {
            let batch = batch_from_result(&text, self_key);
            assert!(
                batch.escalated.is_some(),
                "a non-array decisions field ({ty}) must reach a human: {batch:?}"
            );
            assert!(batch.accepted.is_empty(), "{ty}: {:?}", batch.accepted);
            assert!(batch.bundled.is_empty());
            let reason = format!("decisions must be an array of decision objects (got {ty})");
            assert_eq!(batch.rejected, vec![reason.clone()]);
            let e = batch.escalated.as_ref().unwrap();
            assert_eq!(e.key, REJECTED_KEY);
            assert_eq!(e.needed_before, vec![target.to_string()], "{ty}");
            assert_eq!(e.cost_of_reversal, CostOfReversal::High);
            assert!(validate_shape(e).is_empty(), "{:?}", validate_shape(e));
            for needle in ["決定の要求 1 件", "\n1) #field", reason.as_str()] {
                assert!(e.question.contains(needle), "{needle:?} in {}", e.question);
            }
            assert_eq!(e.cost_note.as_deref(), Some("受け付けなかった決定: #field"));
        }
    }
    // 決定 1 件の形の object は、要約に元の key と問いが入る（受け付けはしない）。
    let shaped = batch_from_result(&format!(r#"{{"decisions":{one}}}"#), Some("a"));
    let question = shaped.escalated.map(|e| e.question).unwrap_or_default();
    assert!(
        question.contains("1) #field w1 question w1?。受け付けなかった理由: decisions must be"),
        "{question}"
    );
    // 欄が無い・`null`・空の配列・JSON でない本文は今までどおり何も作らない。
    for text in [
        r#"{"summary":"s"}"#,
        r#"{"summary":"s","decisions":null}"#,
        r#"{"summary":"s","decisions":[]}"#,
        "not json",
    ] {
        assert_eq!(
            batch_from_result(text, Some("a")),
            WorkerDecisionBatch::default(),
            "{text}"
        );
    }
}

/// 問いを正規の文 `canonical <key>` に替える検査（`verify` は全て通す）。task-ops の `strategy_approval_check` の代わり。
struct Canonical;

impl RequestCheck for Canonical {
    fn question(&self, spec: &DecisionSpec) -> Option<String> {
        Some(format!("canonical {}", spec.key))
    }
    fn verify(&mut self, _: &DecisionSpec) -> Result<(), String> {
        Ok(())
    }
}

/// 付記 2026-12-15（pivot-fix7）D1: 検査を通った要求は `check` の正規の問いで開き、worker の元の問いの全文は進行の 1 行
/// （`progress_lines`）に残る。同じ `result.json` の読み直し（`taken` に正規の問いが記録済み）は正規の問いで照合し、
/// 新しい決定も受け付けなかった要求のまとめ（`escalated`）も作らない。正規の文と違う記録済みの問いの key は今どおり人に出す。
///
/// 守る不変条件: 開く問いは検査が返した文で、元の問いは捨てない。読み直しで決定が増えない（ADR-0079 D3）。
/// 既存の試験で検出できない理由: 既存の batch の試験は全て問いを替えない検査（`Unchecked`）で走り、問いを替える経路と、
/// 替えた後の記録済みの問いと worker の元の問いを照らす読み直しを通さない。dispatcher の `worker_approval_question_` の試験は
/// 1 回の読みだけを見る。
#[test]
fn worker_approval_question_is_rewritten_and_a_reread_opens_nothing() {
    let units = BTreeSet::new();
    let stages = BTreeSet::new();
    let items = field(&[raw("w1", &["self"])]);
    let first = prepare_worker_decisions_verified(
        &items,
        None,
        &units,
        &stages,
        &BTreeMap::new(),
        &BTreeSet::new(),
        8,
        Canonical,
    );
    assert_eq!(first.accepted.len(), 1, "{first:?}");
    assert_eq!(first.accepted[0].question, "canonical w1");
    assert_eq!(
        first.rewritten,
        vec![("w1".to_string(), "question w1?".to_string())]
    );
    let lines = first.progress_lines(8);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with(REWRITTEN_PREFIX), "{}", lines[0]);
    assert!(
        lines[0].contains("worker の元の問い: question w1?"),
        "{}",
        lines[0]
    );

    // 読み直し: 記録済みの問いは正規の文。新しい決定もまとめも作らない。
    let taken: BTreeMap<String, String> = [("w1".to_string(), "canonical w1".to_string())].into();
    let again = prepare_worker_decisions_verified(
        &items,
        None,
        &units,
        &stages,
        &taken,
        &BTreeSet::new(),
        8,
        Canonical,
    );
    assert!(again.accepted.is_empty(), "{again:?}");
    assert!(again.escalated.is_none(), "{again:?}");
    assert!(again.rewritten.is_empty(), "{again:?}");
    // 対照: 記録済みの問いが正規の文と違えば別の要求として人に出す（今どおり）。
    let other: BTreeMap<String, String> = [("w1".to_string(), "canonical w0".to_string())].into();
    let differs = prepare_worker_decisions_verified(
        &items,
        None,
        &units,
        &stages,
        &other,
        &BTreeSet::new(),
        8,
        Canonical,
    );
    assert!(differs.escalated.is_some(), "{differs:?}");
}

/// D7 / R1a (e): `decision.schema.json` の生成スキーマとコミット済みファイルの一致。
#[test]
fn decision_committed_schema_matches_generated() {
    crate::assert_committed_schema("protocol/decision.schema.json", &schema_value());
}

/// ADR 2026-12-09-worker-decision-reask D4: run の unit が答えを待っている決定（`waiting`）を key と問いを変えずに書いた要求は
/// `waits` に入り、新しい決定にも受け付けなかった要求にもならない。key が同じで問いが違う要求は今までどおり受け付けなかった要求の
/// まとめに、答えを待っていない記録済みの key は今までどおり読み直しに、key の違う要求は似た問いでも新しい決定になる。既存の
/// 試験は `waiting` を渡さないので、出し直しが読み直しとして黙って捨てられ unit を止めないこと（ADR の原因 2.）を検出できない。
#[test]
fn worker_redeclared_waiting_decision_waits() {
    let units: BTreeSet<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
    let taken: BTreeMap<String, String> = [
        ("w1".to_string(), "question w1?".to_string()),
        ("h0".to_string(), "question h0?".to_string()),
    ]
    .into();
    let waiting: BTreeSet<String> = ["w1".to_string()].into();
    let mut similar = raw("w2", &["self"]);
    similar["question"] = serde_json::json!("question w1?");
    let items = vec![
        raw("w1", &["self"]),
        raw("w1", &["b"]),
        raw("h0", &["self"]),
        similar,
    ];
    let batch = prepare_worker_decisions(
        &field(&items),
        Some("a"),
        &units,
        &BTreeSet::new(),
        &taken,
        &waiting,
        8,
    );
    assert_eq!(batch.waits, vec!["w1".to_string()]);
    assert_eq!(
        batch
            .accepted
            .iter()
            .map(|d| d.key.as_str())
            .collect::<Vec<_>>(),
        vec!["w2"],
        "a different key is a new decision even with the same question"
    );
    assert_eq!(batch.rejected.len(), 1, "{:?}", batch.rejected);
    assert!(batch.rejected[0].contains("h0"), "{:?}", batch.rejected);
    assert!(batch.escalated.is_none(), "a re-read is not escalated");

    let mut reworded = raw("w1", &["self"]);
    reworded["question"] = serde_json::json!("question w1, reworded?");
    let changed = prepare_worker_decisions(
        &field(&[reworded]),
        Some("a"),
        &units,
        &BTreeSet::new(),
        &taken,
        &waiting,
        8,
    );
    assert!(changed.waits.is_empty());
    assert_eq!(changed.rejected.len(), 1);
    let e = changed
        .escalated
        .expect("a changed question reaches a human");
    assert!(
        e.question.contains("question w1, reworded?"),
        "{}",
        e.question
    );

    let not_waiting = prepare_worker_decisions(
        &field(&items[..1]),
        Some("a"),
        &units,
        &BTreeSet::new(),
        &taken,
        &BTreeSet::new(),
        8,
    );
    assert!(not_waiting.waits.is_empty());
    assert_eq!(not_waiting.rejected.len(), 1, "the plain re-read");
    assert!(not_waiting.escalated.is_none());
}

/// ADR 2026-12-09-worker-decision-reask D3: 答え待ちの前置きの 1 行は、束ね・拒否のまとめと同じ要約（key・問い・選択肢・推奨）。
#[test]
fn pending_line_lists_key_question_options_and_recommendation() {
    let request = request_from_spec(
        &spec("w1", &["a"]),
        Vec::new(),
        DecisionRaisedBy {
            task_id: TaskId::new(),
            run_id: None,
            origin: DecisionOrigin::Worker,
        },
    );
    assert_eq!(
        pending_line(&request),
        format!("- {}", spec_summary(&spec("w1", &["a"])))
    );
    assert!(
        pending_line(&request).starts_with("- w1 question w1?（選択肢: "),
        "{}",
        pending_line(&request)
    );
}

/// 付記 2026-12-16（pivot-fix8）D2: `returned_reasons` は `returned_outcome` の逆で、retry の文の後ろに付いた文からも、進行の 1 行
/// （`progress_lines`）からも返した理由の全部を読む。返した文が無い outcome（理由を別の形で書く上限の問いを含む）は `None`。
/// 既存の試験は返した文が outcome に含まれることだけを見て、読み戻しの書式のずれを検出しない。
#[test]
fn returned_reason_next_run_reads_back_every_returned_reason() {
    let reasons = [
        "missing evidence[0].kind; missing actor.id".to_string(),
        "options: approve と reject の両方が要る".to_string(),
    ];
    let outcome = returned_outcome(&reasons).expect("outcome");
    let joined = reasons.join("; ");
    assert_eq!(returned_reasons(&outcome), Some(joined.as_str()));
    let retried = format!("work_unit_retry: WorkUnit doc を最初からやり直します（1/2）。{outcome}");
    assert_eq!(returned_reasons(&retried), Some(joined.as_str()));
    let batch = WorkerDecisionBatch {
        returned: vec![reasons[0].clone()],
        ..Default::default()
    };
    let lines = batch.progress_lines(1);
    assert_eq!(returned_reasons(&lines[0]), Some(reasons[0].as_str()));
    assert_eq!(returned_outcome(&[]), None);
    for other in ["done", "error(retryable=true): timeout", RETURNED_PREFIX] {
        assert_eq!(returned_reasons(other), None, "{other}");
    }
}
