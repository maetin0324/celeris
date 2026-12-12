//! `strategy_rewrite_detail_*`（task-core）: ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-11（pivot-fix4）D2 の
//! 型の誤りの文の試験。
//!
//! 守る不変条件: 型の誤り・欄の欠けの違反は、欄の path（並びの添字つき）と、欄ごとの表 1 つ（`strategy::hint`）から引いた
//! 期待する型と正しい例を持つ。表は `celeris.strategy/1` の全ての欄を覆う。
//! 既存の試験で検出できない理由: `strategy_contract_required_fields_reported` は Required の path の集合だけを見て、
//! 型の誤りの path（pivot-fix4 の前は空）と detail の文を見ない。表は新しい。

use super::super::hint;
use super::*;

/// 違反の空白を除いた detail（例の JSON の書き方の空白を問わない）。
fn squeezed(v: &Violation) -> String {
    v.detail.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `value` の欄の path（並びの添字は `[]`）を全部集める。参照の要素（kind で型が変わる）の中には降りない。
fn field_paths(prefix: &str, value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                out.insert(path.clone());
                field_paths(&path, v, out);
            }
        }
        Value::Array(items) => {
            let path = format!("{prefix}[]");
            if prefix.ends_with("references") {
                out.insert(path);
                return;
            }
            for item in items {
                if item.is_object() {
                    out.insert(path.clone());
                    field_paths(&path, item, out);
                }
            }
        }
        _ => {}
    }
}

/// 表が baseline の v1 と v2 の全ての欄と、省略できる欄（`change_reason`・`consent`・`source.thread_id`・`cost.note`）を覆う。
#[test]
fn strategy_rewrite_detail_hint_table_covers_every_field() {
    let mut paths = BTreeSet::new();
    for doc in [V1, V2_KEEPS] {
        field_paths("", &serde_json::from_str(doc).unwrap(), &mut paths);
    }
    for optional in [
        "change_reason",
        "consent",
        "consent.granted_by",
        "consent.scope",
        "consent.granted_at",
        "source.thread_id",
        "candidates[].cost.note",
        "evidence[].source.thread_id",
    ] {
        paths.insert(optional.to_string());
    }
    let missing: Vec<_> = paths.iter().filter(|p| hint::lookup(p).is_none()).collect();
    assert!(missing.is_empty(), "fields without a hint: {missing:?}");
    let table: BTreeSet<_> = hint::paths().map(str::to_string).collect();
    let unused: Vec<_> = table.difference(&paths).collect();
    assert!(unused.is_empty(), "hint rows for no field: {unused:?}");
}

/// raw の 1 回目の v2 の形（`rejected_by` が文字列）は、path `candidates[1].rejected_by`・期待する型・正しい例を返す。
/// 並びの要素の型の誤り（`rejected_by` の要素が数）も、並びの欄の行を引く。
#[test]
fn strategy_rewrite_detail_type_error_names_path_type_and_example() {
    let bytes = mutate(|v| v["candidates"][1]["rejected_by"] = "ev-a-refute".into());
    let got = check(&bytes, Intent::Record);
    assert_eq!(got.len(), 1, "{got:?}");
    let v = &got[0];
    assert_eq!(
        (v.rule, v.path.as_str()),
        (Rule::Shape, "candidates[1].rejected_by")
    );
    assert!(v.detail.contains("expected a sequence"), "{v:?}");
    assert!(v.detail.contains("期待: 証拠 id の文字列の並び"), "{v:?}");
    assert!(
        squeezed(v).contains(r#"例"rejected_by":["ev-root-write-size-refute"]"#),
        "{v:?}"
    );
    assert_eq!(
        v.to_string(),
        format!("strategy_invalid candidates[1].rejected_by: {}", v.detail)
    );

    let bytes = mutate(|v| v["candidates"][0]["rejected_by"] = serde_json::json!([7]));
    let got = check(&bytes, Intent::Record);
    assert_eq!(got[0].path, "candidates[0].rejected_by[0]", "{got:?}");
    assert!(
        got[0].detail.contains("期待: 証拠 id の文字列の並び"),
        "{got:?}"
    );
}

/// 入れ子の欄の欠け・無い欄は、serde が指す object の path にその欄の名を足す。根の欄の欠け（`Rule::Required`）も
/// 期待する型と例を持つ。
#[test]
fn strategy_rewrite_detail_missing_and_unknown_fields_name_the_field() {
    let bytes = mutate(|v| {
        v["candidates"][0]
            .as_object_mut()
            .unwrap()
            .remove("experiment");
    });
    let got = check(&bytes, Intent::Record);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].path, "candidates[0].experiment", "{got:?}");
    assert!(got[0].detail.contains("missing field"), "{got:?}");
    assert!(
        squeezed(&got[0]).contains(r#"例"experiment":{"content":"#),
        "{got:?}"
    );

    let bytes = mutate(|v| v["candidates"][0]["rejectedBy"] = serde_json::json!(["x"]));
    let got = check(&bytes, Intent::Record);
    assert_eq!(got[0].path, "candidates[0].rejectedBy", "{got:?}");
    assert!(
        got[0].detail.contains("celeris.strategy/1 に無い欄"),
        "{got:?}"
    );

    let bytes = mutate(|v| {
        v.as_object_mut().unwrap().remove("held_assumptions");
    });
    let got = check(&bytes, Intent::Record);
    assert_eq!(
        (got[0].rule, got[0].path.as_str()),
        (Rule::Required, "held_assumptions")
    );
    assert!(
        squeezed(&got[0]).contains(r#"例"held_assumptions":[{"id":"#),
        "{got:?}"
    );
}

/// path は serde_json の誤りの位置から決める（`strategy::locate`）。中身を貯めてから読む参照の要素（`kind` の tag）の誤りは
/// 並びの終わりの位置になるが、直前の要素を指す（途中の要素・最後の要素）。参照の中の欠けた欄は参照の要素の行を引く。
/// 語彙の誤り・入れ物の位置の型の誤り・1 行の JSON も同じ path。2 番目以降の要素が入れ物の型の誤りのときは、位置から要素を
/// 決められないので並びの欄の path にする（誤った添字を書かない）。
#[test]
fn strategy_rewrite_detail_error_position_names_the_element() {
    let path_of = |bytes: &[u8]| {
        let got = check(bytes, Intent::Record);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].rule, Rule::Shape, "{got:?}");
        got[0].clone()
    };
    let compact = |f: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(V1).unwrap();
        f(&mut v);
        serde_json::to_vec(&v).unwrap()
    };

    // 参照の途中の要素（commit）の欠けた欄。
    let drop_sha = |v: &mut Value| {
        v["evidence"][0]["references"][1]
            .as_object_mut()
            .unwrap()
            .remove("sha");
    };
    for bytes in [mutate(drop_sha), compact(&drop_sha)] {
        let got = path_of(&bytes);
        assert_eq!(got.path, "evidence[0].references[1].sha", "{got:?}");
        assert!(got.detail.contains("missing field `sha`"), "{got:?}");
        assert!(
            got.detail.contains("期待: 参照の object（kind は"),
            "{got:?}"
        );
    }
    // 参照の最後の要素（url）の欠けた欄。
    let got = path_of(&mutate(|v| {
        v["evidence"][1]["references"][1]
            .as_object_mut()
            .unwrap()
            .remove("url");
    }));
    assert_eq!(got.path, "evidence[1].references[1].url", "{got:?}");
    // 参照の kind の語彙の誤り。
    let got = path_of(&mutate(|v| {
        v["evidence"][0]["references"][0]["kind"] = "blob".into()
    }));
    assert_eq!(got.path, "evidence[0].references[0].kind", "{got:?}");
    // 証拠の語彙の誤り。
    let got = path_of(&mutate(|v| v["evidence"][2]["stance"] = "maybe".into()));
    assert_eq!(got.path, "evidence[2].stance", "{got:?}");
    assert!(
        got.detail.contains("期待: support・refute・unknown"),
        "{got:?}"
    );
    // object の欄に文字列。
    let got = path_of(&mutate(|v| v["acl"] = "internal".into()));
    assert_eq!(got.path, "acl", "{got:?}");
    assert!(got.detail.contains("期待: 公開範囲の object"), "{got:?}");
    // 並びの最初の要素が入れ物の型の誤り。
    let got = path_of(&mutate(|v| {
        v["candidates"][0]["rejected_by"] = serde_json::json!([{"id": "x"}])
    }));
    assert_eq!(got.path, "candidates[0].rejected_by[0]", "{got:?}");
    // 2 番目以降の要素が入れ物の型の誤り: 並びの欄。
    let got = path_of(&mutate(|v| {
        v["candidates"][0]["rejected_by"] = serde_json::json!(["ev-a", {"id": "x"}])
    }));
    assert_eq!(got.path, "candidates[0].rejected_by", "{got:?}");
    assert!(
        got.detail.contains("期待: 証拠 id の文字列の並び"),
        "{got:?}"
    );
}
