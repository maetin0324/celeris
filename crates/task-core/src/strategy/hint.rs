//! ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D2: `celeris.strategy/1` の欄ごとの期待する型と
//! 正しい例の表（例の正本はこの表 1 つ）。型の誤り（[`Rule::Shape`](super::Rule::Shape)）と必須の欄の欠け
//! （[`Rule::Required`](super::Rule::Required)）の detail は [`expectation`] でこの表から引く。dispatcher の承認の要求の検査・
//! CoS の gate・`celerisctl strategy check` は同じ [`validate_document`](super::validate_document) を通るので、文はどれも同じ。

/// 欄の path（並びの添字は `[]`）、期待する型、正しい例（JSON の `"欄": 値` の形）。
const FIELDS: &[(&str, &str, &str)] = &[
    (
        "schema",
        "文字列 celeris.strategy/1",
        r#""schema": "celeris.strategy/1""#,
    ),
    (
        "project_id",
        "文書を作った task の案件の id の文字列",
        r#""project_id": "<案件の id>""#,
    ),
    (
        "strategy_id",
        "[a-z0-9-]{1,40} の文字列",
        r#""strategy_id": "goal-loop""#,
    ),
    ("version", "1 以上の整数", r#""version": 2"#),
    (
        "supersedes",
        "前の版の成果物の object（v1 は null）",
        r#""supersedes": {"task_id": "<前の版を作った task の id>", "name": "strategy/goal-loop/v1.json", "sha256": "<前の版の 64 桁の hex>"}"#,
    ),
    (
        "supersedes.task_id",
        "task の id の文字列",
        r#""task_id": "<前の版を作った task の id>""#,
    ),
    (
        "supersedes.name",
        "文字列 strategy/<strategy_id>/v<version>.json",
        r#""name": "strategy/goal-loop/v1.json""#,
    ),
    (
        "supersedes.sha256",
        "64 桁の小文字 hex の文字列",
        r#""sha256": "<前の版の 64 桁の hex>""#,
    ),
    (
        "change_reason",
        "変更の理由の文字列",
        r#""change_reason": "v1 の候補 A を反証 ev-a-refute で却下し、B を選ぶ""#,
    ),
    (
        "idempotency_key",
        "文字列 strategy:<strategy_id>:v<version>",
        r#""idempotency_key": "strategy:goal-loop:v2""#,
    ),
    (
        "source",
        "出典の object",
        r#""source": {"kind": "celeris_task_run", "label": "v1 の root の計測"}"#,
    ),
    (
        "source.kind",
        "celeris_cos_thread・human_paste・mcp_client・markdown_import・celeris_task_run のどれかの文字列",
        r#""kind": "celeris_task_run""#,
    ),
    ("source.label", "文字列", r#""label": "v1 の root の計測""#),
    (
        "source.thread_id",
        "chat の thread の id の文字列",
        r#""thread_id": "<thread の id>""#,
    ),
    (
        "actor",
        "書き手の object",
        r#""actor": {"kind": "worker", "id": "<CELERIS_RUN_ID の値>"}"#,
    ),
    (
        "actor.kind",
        "human・cos・mcp・worker のどれかの文字列",
        r#""kind": "worker""#,
    ),
    (
        "actor.id",
        "書き手の id の文字列（worker は run の id）",
        r#""id": "<CELERIS_RUN_ID の値>""#,
    ),
    (
        "source_revision",
        "依頼と Roadmap の版の object",
        r#""source_revision": {"request_sha256": "<依頼の 64 桁の hex>", "roadmap_version": 1}"#,
    ),
    (
        "source_revision.request_sha256",
        "64 桁の小文字 hex の文字列",
        r#""request_sha256": "<依頼の 64 桁の hex>""#,
    ),
    (
        "source_revision.roadmap_version",
        "整数か null",
        r#""roadmap_version": 1"#,
    ),
    (
        "timestamp",
        "RFC 3339 の文字列",
        r#""timestamp": "2026-12-11T05:45:00Z""#,
    ),
    (
        "consent",
        "人の許可の object",
        r#""consent": {"granted_by": "human:<名前>", "scope": "summary", "granted_at": "2026-12-11T05:45:00Z"}"#,
    ),
    (
        "consent.granted_by",
        "文字列 human:<名前>",
        r#""granted_by": "human:<名前>""#,
    ),
    (
        "consent.scope",
        "selected_excerpt か summary の文字列",
        r#""scope": "summary""#,
    ),
    (
        "consent.granted_at",
        "RFC 3339 の文字列",
        r#""granted_at": "2026-12-11T05:45:00Z""#,
    ),
    (
        "acl",
        "公開範囲の object",
        r#""acl": {"classification": "internal", "outbound": false}"#,
    ),
    (
        "acl.classification",
        "internal か confidential の文字列",
        r#""classification": "internal""#,
    ),
    ("acl.outbound", "真偽値", r#""outbound": false"#),
    (
        "decision_state",
        "discussion・proposed・withdrawn のどれかの文字列（approved・rejected は書けない）",
        r#""decision_state": "proposed""#,
    ),
    (
        "research_question",
        "問いの object",
        r#""research_question": {"text": "<問い>", "references": [{"kind": "task", "task_id": "<task の id>"}]}"#,
    ),
    ("research_question.text", "文字列", r#""text": "<問い>""#),
    (
        "research_question.references",
        "参照の object の並び",
        r#""references": [{"kind": "task", "task_id": "<task の id>"}]"#,
    ),
    (
        "research_question.references[]",
        "参照の object（kind は commit・url・task・knowledge・chat・artifact のどれか）",
        r#"{"kind": "task", "task_id": "<task の id>"}"#,
    ),
    (
        "candidates",
        "候補の object の並び（2〜8 件）",
        r#""candidates": [{"id": "continue-pilots", "…": "…"}]"#,
    ),
    (
        "candidates[]",
        "候補の object",
        r#"{"id": "continue-pilots", "title": "…", "approach": "…", "decision_method": "…", "cost": {"usd_max": 5.0, "wall_hours_max": 2.0}, "reevaluate_when": ["…"], "state": "open", "experiment": {"content": "…", "discriminates": ["h-a"], "budget": {"usd_max": 1.0, "wall_hours_max": 0.5}}, "expected_information_value": "…", "stop_when": ["…"]}"#,
    ),
    (
        "candidates[].id",
        "[a-z0-9-]{1,40} の文字列",
        r#""id": "continue-pilots""#,
    ),
    (
        "candidates[].title",
        "文字列",
        r#""title": "pilot を続けて閾値を測る""#,
    ),
    (
        "candidates[].approach",
        "文字列",
        r#""approach": "<進め方>""#,
    ),
    (
        "candidates[].decision_method",
        "文字列",
        r#""decision_method": "<採否の判定の方法>""#,
    ),
    (
        "candidates[].cost",
        "費用の上限の object",
        r#""cost": {"usd_max": 5.0, "wall_hours_max": 2.0}"#,
    ),
    (
        "candidates[].cost.usd_max",
        "0 以上の数",
        r#""usd_max": 5.0"#,
    ),
    (
        "candidates[].cost.wall_hours_max",
        "0 以上の数",
        r#""wall_hours_max": 2.0"#,
    ),
    (
        "candidates[].cost.note",
        "文字列",
        r#""note": "<費用の注>""#,
    ),
    (
        "candidates[].risks",
        "文字列の並び",
        r#""risks": ["<危険>"]"#,
    ),
    (
        "candidates[].reevaluate_when",
        "文字列の並び",
        r#""reevaluate_when": ["<見直す条件>"]"#,
    ),
    (
        "candidates[].hypotheses",
        "仮説 id の文字列の並び",
        r#""hypotheses": ["h-cycle-edges"]"#,
    ),
    ("candidates[].selected", "真偽値", r#""selected": true"#),
    (
        "candidates[].state",
        "open か rejected の文字列",
        r#""state": "rejected""#,
    ),
    (
        "candidates[].rejected_by",
        "証拠 id の文字列の並び",
        r#""rejected_by": ["ev-root-write-size-refute"]"#,
    ),
    (
        "candidates[].experiment",
        "最小の識別実験の object",
        r#""experiment": {"content": "<実験>", "discriminates": ["h-cycle-edges"], "budget": {"usd_max": 1.0, "wall_hours_max": 0.5}}"#,
    ),
    (
        "candidates[].experiment.content",
        "文字列",
        r#""content": "<実験>""#,
    ),
    (
        "candidates[].experiment.discriminates",
        "仮説 id の文字列の並び",
        r#""discriminates": ["h-cycle-edges"]"#,
    ),
    (
        "candidates[].experiment.budget",
        "実験の予算の object",
        r#""budget": {"usd_max": 1.0, "wall_hours_max": 0.5}"#,
    ),
    (
        "candidates[].experiment.budget.usd_max",
        "0 以上の数",
        r#""usd_max": 1.0"#,
    ),
    (
        "candidates[].experiment.budget.wall_hours_max",
        "0 以上の数",
        r#""wall_hours_max": 0.5"#,
    ),
    (
        "candidates[].expected_information_value",
        "文字列",
        r#""expected_information_value": "<実験で分かること>""#,
    ),
    (
        "candidates[].stop_when",
        "文字列の並び",
        r#""stop_when": ["<止める条件>"]"#,
    ),
    (
        "held_assumptions",
        "保留する前提の object の並び（無ければ []）",
        r#""held_assumptions": [{"id": "a-budget", "statement": "<前提>", "revisit_when": "<確かめに戻る条件>"}]"#,
    ),
    (
        "held_assumptions[]",
        "保留する前提の object",
        r#"{"id": "a-budget", "statement": "<前提>", "revisit_when": "<確かめに戻る条件>"}"#,
    ),
    (
        "held_assumptions[].id",
        "[a-z0-9-]{1,40} の文字列",
        r#""id": "a-budget""#,
    ),
    (
        "held_assumptions[].statement",
        "文字列",
        r#""statement": "<前提>""#,
    ),
    (
        "held_assumptions[].revisit_when",
        "文字列",
        r#""revisit_when": "<確かめに戻る条件>""#,
    ),
    (
        "hypotheses",
        "仮説の object の並び",
        r#""hypotheses": [{"id": "h-cycle-edges", "…": "…"}]"#,
    ),
    (
        "hypotheses[]",
        "仮説の object",
        r#"{"id": "h-cycle-edges", "statement": "<主張>", "confidence": "estimated", "falsified_by": "<反証の条件>", "evidence": ["ev-baseline"]}"#,
    ),
    (
        "hypotheses[].id",
        "[a-z0-9-]{1,40} の文字列",
        r#""id": "h-cycle-edges""#,
    ),
    (
        "hypotheses[].statement",
        "文字列",
        r#""statement": "<主張>""#,
    ),
    (
        "hypotheses[].confidence",
        "confirmed・estimated・contradicted・needs_decision のどれかの文字列",
        r#""confidence": "contradicted""#,
    ),
    (
        "hypotheses[].falsified_by",
        "文字列",
        r#""falsified_by": "<反証の条件>""#,
    ),
    (
        "hypotheses[].evidence",
        "証拠 id の文字列の並び",
        r#""evidence": ["ev-baseline", "ev-root-write-size-refute"]"#,
    ),
    (
        "evidence",
        "証拠の object の並び",
        r#""evidence": [{"id": "ev-baseline", "…": "…"}]"#,
    ),
    (
        "evidence[]",
        "証拠の object",
        r#"{"id": "ev-root-write-size-refute", "stance": "refute", "hypothesis": "h-cycle-edges", "statement": "<観察>", "observed_at": "2026-12-11T05:40:00Z", "references": [{"kind": "task", "task_id": "<task の id>"}]}"#,
    ),
    (
        "evidence[].id",
        "[a-z0-9-]{1,40} の文字列",
        r#""id": "ev-root-write-size-refute""#,
    ),
    (
        "evidence[].stance",
        "support・refute・unknown のどれかの文字列",
        r#""stance": "refute""#,
    ),
    (
        "evidence[].hypothesis",
        "仮説 id の文字列",
        r#""hypothesis": "h-cycle-edges""#,
    ),
    ("evidence[].statement", "文字列", r#""statement": "<観察>""#),
    (
        "evidence[].observed_at",
        "RFC 3339 の文字列",
        r#""observed_at": "2026-12-11T05:40:00Z""#,
    ),
    (
        "evidence[].source",
        "出典の object",
        r#""source": {"kind": "celeris_task_run", "label": "<出典>"}"#,
    ),
    (
        "evidence[].source.kind",
        "celeris_cos_thread・human_paste・mcp_client・markdown_import・celeris_task_run のどれかの文字列",
        r#""kind": "celeris_task_run""#,
    ),
    ("evidence[].source.label", "文字列", r#""label": "<出典>""#),
    (
        "evidence[].source.thread_id",
        "chat の thread の id の文字列",
        r#""thread_id": "<thread の id>""#,
    ),
    (
        "evidence[].references",
        "参照の object の並び",
        r#""references": [{"kind": "task", "task_id": "<task の id>"}]"#,
    ),
    (
        "evidence[].references[]",
        "参照の object（kind は commit・url・task・knowledge・chat・artifact のどれか）",
        r#"{"kind": "task", "task_id": "<task の id>"}"#,
    ),
];

/// path の並びの添字（`[0]`）を `[]` にした形（表の引き口）。
pub(super) fn pattern(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut in_index = false;
    for c in path.chars() {
        match c {
            '[' => {
                in_index = true;
                out.push('[');
            }
            ']' => {
                in_index = false;
                out.push(']');
            }
            _ if in_index => {}
            _ => out.push(c),
        }
    }
    out
}

/// path の欄の行（行の path、期待する型、例）。表に無い並びの要素は、並びの欄の行を使う（`candidates[0].rejected_by[1]` は
/// `candidates[].rejected_by`）。参照の要素の中の欄（kind で欄が変わるので表に行が無い。例 欠けた
/// `references[0].sha`）は、参照の要素の行を使う。
fn row_of(path: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let pattern = pattern(path);
    let row = |key: &str| {
        let mut key = key.to_string();
        loop {
            if let Some(row) = FIELDS.iter().find(|(p, _, _)| *p == key) {
                return Some(row);
            }
            key = key.strip_suffix("[]")?.to_string();
        }
    };
    row(&pattern).or_else(|| {
        let (element, _) = pattern.rsplit_once('.')?;
        element
            .ends_with("references[]")
            .then(|| row(element))
            .flatten()
    })
}

/// path の欄の（期待する型、例）。
pub(super) fn lookup(path: &str) -> Option<(&'static str, &'static str)> {
    row_of(path).map(|(_, expected, example)| (*expected, *example))
}

/// 付記 2026-12-16（pivot-fix8）D2: 型の誤りの欄 `path` を置き換える（置き換える path、表の正しい例の値）。置き換える path は
/// 引いた行の欄（並びの要素の誤りは並びの欄、参照の中の欄は参照の要素）。表に無い欄（型に無い欄）は `None`（消す）。
pub(super) fn replacement(path: &str) -> Option<(String, serde_json::Value)> {
    let (key, _, _) = row_of(path)?;
    let target = prefix_of(path, key)?;
    Some((target, example_value(key)?))
}

/// `path` の前の部分のうち、添字を `[]` にした形が `key` になるもの。
fn prefix_of(path: &str, key: &str) -> Option<String> {
    let cuts = path
        .char_indices()
        .filter_map(|(i, c)| match c {
            '.' | '[' => Some(i),
            ']' => Some(i + 1),
            _ => None,
        })
        .chain(std::iter::once(path.len()));
    cuts.map(|i| &path[..i])
        .find(|prefix| pattern(prefix) == key)
        .map(str::to_string)
}

/// 行の例（`"欄": 値` か値そのもの）の値。
pub(super) fn example_value(path: &str) -> Option<serde_json::Value> {
    let (_, _, example) = FIELDS.iter().find(|(p, _, _)| *p == path)?;
    serde_json::from_str(example).ok().or_else(|| {
        let wrapped: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&format!("{{{example}}}")).ok()?;
        let mut values = wrapped.into_iter();
        match (values.next(), values.next()) {
            (Some((_, value)), None) => Some(value),
            _ => None,
        }
    })
}

/// 表の行の数（繰り返しの上限に足す。例の値が持ち込む欄の分）。
pub(super) fn rows() -> usize {
    FIELDS.len()
}

/// detail の末尾に足す文（`期待: <型>。例 <例>`）。表に無い欄（`celeris.strategy/1` に無い欄）は消すことを書く。
pub(super) fn expectation(path: &str) -> String {
    match lookup(path) {
        Some((expected, example)) => format!("期待: {expected}。例 {example}"),
        None => "期待: celeris.strategy/1 に無い欄なので消す".to_string(),
    }
}

#[cfg(test)]
pub(super) fn paths() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|(p, _, _)| *p)
}
