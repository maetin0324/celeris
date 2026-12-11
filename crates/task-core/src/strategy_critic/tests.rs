//! ADR 2026-11-22-strategy-review-critic D3.1・D7.2 の対象の導出の試験（prefix `strategy_critic_`）。

use super::*;
use crate::{ArtifactRef, Event};

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// file の無い workspace の読み手（読めない記録は数える。fail closed）。
fn no_files(_: &ArtifactRef) -> Option<Vec<u8>> {
    None
}

fn produced(seq: u64, run_id: &str, name: &str, sha256: &str) -> (u64, Event) {
    (
        seq,
        Event::ArtifactProduced {
            run_id: run_id.into(),
            artifact: ArtifactRef {
                name: name.into(),
                path: format!("artifacts/{name}"),
                sha256: sha256.into(),
                kind: "file".into(),
                declared: true,
            },
        },
    )
}

/// 不変条件: 対象は task のすべての run（WorkUnit の run を含む）の `ArtifactProduced` から集め、`strategy_id` ごとに最大の版
/// だけを返す。review する run が文書を作り直さなくても対象に入る。base には対象を導く関数が無い。
#[test]
fn strategy_critic_subjects_latest_version_over_all_runs() {
    let events = vec![
        produced(
            1,
            "wu-run-1",
            &crate::strategy::artifact_name("arch", 1),
            SHA_A,
        ),
        produced(
            2,
            "wu-run-2",
            &crate::strategy::artifact_name("arch", 2),
            SHA_B,
        ),
        produced(3, "run-final", "summary.md", SHA_A),
        produced(
            4,
            "wu-run-1",
            &crate::strategy::artifact_name("other", 1),
            SHA_A,
        ),
    ];
    let subjects = critic_subjects(&events, no_files);
    let got: Vec<(&str, u32, &str, bool)> = subjects
        .iter()
        .map(|s| {
            (
                s.strategy_id.as_str(),
                s.version,
                s.sha256.as_str(),
                s.conflict,
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![("arch", 2, SHA_B, false), ("other", 1, SHA_A, false)]
    );
    assert_eq!(subjects[0].name, "strategy/arch/v2.json");
    assert_eq!(subjects[0].path, "artifacts/strategy/arch/v2.json");
}

/// 不変条件: 戦略の成果物の名前（`artifact_name` の形）に一致しない成果物しか無い task は対象が空で、Critic と無関係。
/// 似た名前（拡張子・先頭の dir・版の書き方の違い）は対象にしない。
#[test]
fn strategy_critic_subjects_empty_without_strategy_artifact() {
    let events = vec![
        produced(1, "r", "summary.md", SHA_A),
        produced(2, "r", "strategy/arch/v1.md", SHA_A),
        produced(3, "r", "notes/strategy/arch/v1.json", SHA_A),
        produced(4, "r", "strategy/arch/v01.json", SHA_A),
        produced(5, "r", "strategy/arch/1.json", SHA_A),
        produced(6, "r", "strategy//v1.json", SHA_A),
        produced(7, "r", "strategy/a/b/v1.json", SHA_A),
    ];
    assert!(critic_subjects(&events, no_files).is_empty());
    assert!(critic_subjects(&[], no_files).is_empty());
}

/// 不変条件: 同じ name に 2 つの sha256 があれば、その対象は衝突として印が付く（子 2 D1.4 と同じ規則）。`sha256:` の
/// 前置きの有無は同じ値とみなす。
#[test]
fn strategy_critic_same_name_two_sha_is_conflict() {
    let name = crate::strategy::artifact_name("arch", 1);
    let events = vec![
        produced(1, "r1", &name, SHA_A),
        produced(2, "r2", &name, &format!("sha256:{SHA_A}")),
    ];
    assert!(!critic_subjects(&events, no_files)[0].conflict);
    let events = vec![
        produced(1, "r1", &name, SHA_A),
        produced(2, "r2", &name, SHA_B),
    ];
    let subjects = critic_subjects(&events, no_files);
    assert_eq!(subjects.len(), 1);
    assert!(subjects[0].conflict);
}

/// 不変条件: 基準は C1〜C5 の固定の 5 項目で、文書や run から変えられない定数である。
#[test]
fn strategy_critic_rubric_is_fixed_c1_to_c5() {
    let ids: Vec<&str> = CRITIC_RUBRIC.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec!["C1", "C2", "C3", "C4", "C5"]);
    assert!(CRITIC_RUBRIC.iter().all(|(_, text)| !text.is_empty()));
}

// ---------------------------------------------------------------- 付記 2026-12-11（pivot-fix4）D3 の読み手としての Critic の対象

const V2: &str = include_str!("../strategy/fixtures/v2-keeps-refute.json");
const SID: &str = "arch-v4-cycle";

fn sha_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// v2 の文書の byte 列。`rejected_by_string` なら rejected の候補の `rejected_by` を文字列にした型に合わない版（raw の
/// rejected の 1 回目と同じ形）。`title` が空でなければ候補 0 の title を変えた別の型に合う版。
fn v2_doc(rejected_by_string: bool, title: &str) -> Vec<u8> {
    let mut doc: serde_json::Value = serde_json::from_str(V2).expect("fixture");
    if rejected_by_string {
        doc["candidates"][1]["rejected_by"] = serde_json::json!("e-pilot-refute");
    }
    if !title.is_empty() {
        doc["candidates"][0]["title"] = serde_json::json!(title);
    }
    serde_json::to_vec_pretty(&doc).expect("json")
}

fn produced_at(seq: u64, run_id: &str, path: &str, sha256: &str) -> (u64, Event) {
    let (_, mut event) = produced(seq, run_id, &crate::strategy::artifact_name(SID, 2), sha256);
    if let Event::ArtifactProduced { artifact, .. } = &mut event {
        artifact.path = path.into();
    }
    (seq, event)
}

/// 付記 pivot-fix4 D3: 型に合わない v2 を記録した後に同じ path を正しい v2 に書き直して記録した task は、Critic の対象が
/// 正しい v2 の 1 件だけで衝突しない（型に合わない記録と書き換わった記録は数えない）。
///
/// 守る不変条件: Critic の対象は idempotency の key と同じ記録だけを数える（stub-writer の stub の手順で、書き直した v2 の
/// 文書 task が final review の `strategy_critic` で「has two sha256 (conflict)」になった）。
/// 既存の試験で検出できない理由: `strategy_critic_same_name_two_sha_is_conflict` は file の無い sha256 だけで、記録の file の
/// 中身（型・書き換え）を見る試験が無い。
#[test]
fn strategy_rewrite_key_critic_rewritten_v2_is_one_subject_without_conflict() {
    let invalid = v2_doc(true, "");
    let valid = v2_doc(false, "");
    let (invalid_sha, valid_sha) = (sha_hex(&invalid), sha_hex(&valid));
    assert_ne!(invalid_sha, valid_sha);
    let path = format!("artifacts/{}", crate::strategy::artifact_name(SID, 2));
    let events = vec![
        produced_at(1, "run-1", &path, &invalid_sha),
        produced_at(2, "run-2", &path, &valid_sha),
    ];
    // 同じ path の書き直しなので、file は今は正しい v2 の byte 列だけ。
    let read = |_: &ArtifactRef| Some(valid.clone());
    let subjects = critic_subjects(&events, read);
    assert_eq!(subjects.len(), 1, "{subjects:?}");
    assert!(!subjects[0].conflict, "{subjects:?}");
    assert_eq!(subjects[0].sha256, valid_sha);
    assert_eq!(subjects[0].version, 2);
    assert_eq!(subjects[0].path, path);
}

/// 対照: 型に合う 2 つの v2（sha256 違い）がどちらも記録のまま読めるなら、今どおり衝突する。file が読めない記録も数える
/// （fail closed）ので、読めない 2 つの sha256 も衝突する。
///
/// 守る不変条件: 書き直しの扱いを変えても、同じ版に 2 つの有効な文書がある task は Critic の条件で不合格になる。
/// 既存の試験で検出できない理由: 既存の衝突の試験は file を読まない（読み手の無い）導き方だけを見る。
#[test]
fn strategy_rewrite_key_critic_two_valid_v2_still_conflict() {
    let first = v2_doc(false, "");
    let second = v2_doc(false, "書き直した別の案");
    let (first_sha, second_sha) = (sha_hex(&first), sha_hex(&second));
    assert_ne!(first_sha, second_sha);
    let events = vec![
        produced_at(1, "run-1", "artifacts/a/v2.json", &first_sha),
        produced_at(2, "run-2", "artifacts/b/v2.json", &second_sha),
    ];
    let read = |a: &ArtifactRef| {
        Some(if a.path == "artifacts/a/v2.json" {
            first.clone()
        } else {
            second.clone()
        })
    };
    let subjects = critic_subjects(&events, read);
    assert_eq!(subjects.len(), 1, "{subjects:?}");
    assert!(subjects[0].conflict, "two valid v2 still conflict");
    assert_eq!(subjects[0].sha256, second_sha);
}

/// 付記 pivot-fix4 D3: Critic の対象と idempotency の key は同じ記録を数える。記録 1 件の 4 つの場合（型に合う・型に
/// 合わない・書き換わった・読めない）で、`critic_subjects` に対象が出るのは `record_sha256s` がその sha256 を返すときだけ。
///
/// 守る不変条件: 数えるかの判定は `strategy::counts_record` の 1 か所で、読み手ごとに filter が無い。
/// 既存の試験で検出できない理由: 2 つの読み手を同じ入力で比べる試験が無い（直す前の Critic の対象は型と書き換えを見ない）。
#[test]
fn strategy_rewrite_key_critic_counts_the_same_records_as_record_sha256s() {
    let valid = v2_doc(false, "");
    let invalid = v2_doc(true, "");
    let other = v2_doc(false, "書き直した別の案");
    let cases: [(&str, &str, Option<Vec<u8>>, bool); 4] = [
        ("valid", &sha_hex(&valid), Some(valid.clone()), true),
        (
            "type-invalid",
            &sha_hex(&invalid),
            Some(invalid.clone()),
            false,
        ),
        ("overwritten", &sha_hex(&valid), Some(other.clone()), false),
        ("unreadable", &sha_hex(&valid), None, true),
    ];
    for (label, sha, bytes, counted) in cases {
        let events = vec![produced_at(1, "run-1", "artifacts/v2.json", sha)];
        let Event::ArtifactProduced { artifact, .. } = &events[0].1 else {
            unreachable!("produced_at makes an ArtifactProduced");
        };
        let keys = crate::strategy::record_sha256s([artifact], |_| bytes.clone());
        let subjects = critic_subjects(&events, |_| bytes.clone());
        assert_eq!(!keys.is_empty(), counted, "{label}: record_sha256s");
        assert_eq!(!subjects.is_empty(), counted, "{label}: critic_subjects");
        assert_eq!(
            crate::strategy::counts_record(artifact, bytes.as_deref()),
            counted,
            "{label}: counts_record"
        );
    }
}
