//! 人の修正・採否が Web と同じ API から controller の tick に反映される E2E（接頭辞 `goal_loop_human_ops_e2e_`。
//! ADR 2026-12-07-goal-loop-human-ops-e2e-harness、記録は agent-docs/progress/2026-12-07-goal-loop-human-ops-e2e/）。
//!
//! 土台は `support::human_ops::HumanOpsWorld`: 一時 DB、本番の組み立ての API の router を人の token（`human:web`）と
//! CoS の run の bearer で in-process に呼び、本番の `build_dispatcher` に control-ts の bundle（`support::script_compare`）
//! の `TsProjectDecider` を入れて controller の tick を仮想時刻で回す。LLM を呼ばない。本番の DB・config・daemon に
//! 触れない。bundle が無いと SKIP になるので `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で走らせる（SKIP でなく失敗）。
//!
//! 守る不変条件と、既存の試験で検出できない理由:
//! - Roadmap の修正（CoS が版 2 を提案し、人が `POST …/roadmap/proposals/{v}/decide` で採否を決める）が、次の
//!   controller の tick の判定の入力（承認済みの版の Outcome）を決める。承認なら版 2 の Outcome で root を起こし、root は
//!   版 2 を写す。却下なら版 1 のまま（却下は human_epoch を進めないので、次の判定は人の `POST …/controller/wake` で
//!   求める）。どちらも再起動（`SqliteStore::open` と dispatcher の作り直し）の後の tick で root を重複して起こさない。既存の `authority_ledger_roadmap_*`（task-api）は API と許可の判定だけで tick を
//!   通さず、`long_horizon_pilot_`・`project_controller_core_` は Roadmap を store に直接書き、HTTP の経路（人の token の
//!   検査・承認と同じ tx の human_epoch の前進）と CoS の提案の経路を通さない。

mod support;

use serde_json::{Value, json};
use support::human_ops::{HUMAN_ACTOR, HumanOpsWorld, approve_roadmap, outcome};
use time::OffsetDateTime;

const TEST: &str = "goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject";
const O1_ACCEPTANCE: &str = "計測 script が 3 回の反復で同じ値を出す";
const O2_ACCEPTANCE: &str = "報告に p50 と p95 の表がある";

/// 依頼文の block は `o1` だけ（Roadmap の版が依頼文の block に代わることも見る）。
const REQUEST: &str = "BenchFS の長期改善。\n\
```celeris-outcomes\n\
[{\"id\":\"o1\",\"title\":\"計測の土台\",\"acceptance\":[\"計測 script が 3 回の反復で同じ値を出す\"]}]\n\
```\n";

/// 人が版 1（`o1`）を承認済みの案件で、CoS が版 2（`o1` を取り下げ `o2` を足す）を提案した世界。controller はまだ
/// tick していない。
async fn with_v2_proposed() -> Option<HumanOpsWorld> {
    let mut w = HumanOpsWorld::start(TEST, REQUEST, |store, project| {
        let v1 = approve_roadmap(
            store,
            project,
            vec![outcome("o1", &[O1_ACCEPTANCE], &[])],
            HUMAN_ACTOR,
            OffsetDateTime::now_utc(),
        );
        assert_eq!(v1, 1);
    })
    .await?;
    let body = json!({
        "base_version": 1,
        "change_reason": "計測の土台は別の案件で済んだので、性能の報告に切り替える",
        "outcomes": [
            {"id": "o1", "title": "計測の土台", "acceptance": [O1_ACCEPTANCE], "priority": 0,
             "depends_on": [], "dropped": true},
            {"id": "o2", "title": "性能の報告", "acceptance": [O2_ACCEPTANCE], "priority": 0,
             "depends_on": [], "dropped": false},
        ],
    });
    let path = w.project_path("/roadmap/proposals");
    let r = w.cos("POST", &path, body).await;
    assert!(
        r.status == 200 || r.status == 201,
        "CoS roadmap_propose: {} {}",
        r.status,
        r.body
    );
    assert_eq!(version_status(&w, 2).await.as_deref(), Some("proposed"));
    assert_eq!(
        approved_version(&w).await,
        1,
        "a proposal does not move the version"
    );
    assert!(w.roots().is_empty(), "no tick yet");
    Some(w)
}

/// `GET …/roadmap` の版（今の approved の版）。
async fn approved_version(w: &HumanOpsWorld) -> i64 {
    let r = w.get(&w.project_path("/roadmap")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["version"].as_i64().expect("version")
}

/// `GET …/roadmap/history` の版 `version` の状態。
async fn version_status(w: &HumanOpsWorld, version: i64) -> Option<String> {
    let r = w.get(&w.project_path("/roadmap/history")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["versions"]
        .as_array()
        .expect("versions")
        .iter()
        .find(|v| v["version"].as_i64() == Some(version))
        .and_then(|v| v["status"].as_str().map(str::to_owned))
}

/// 人の token で版 `version` を決める（Web の「承認」「却下」の button と同じ POST）。
async fn decide(w: &HumanOpsWorld, version: i64, decision: &str) -> Value {
    let path = w.project_path(&format!("/roadmap/proposals/{version}/decide"));
    let r = w
        .human(
            "POST",
            &path,
            json!({"decision": decision, "note": "人が確かめた"}),
        )
        .await;
    assert_eq!(r.status, 200, "decide {decision}: {}", r.body);
    r.body
}

/// 次の tick で root が 1 件起き、その root が `outcome` を提案し、Roadmap の版 `version` を写したことを確かめる。
/// 再起動（`SqliteStore::open` と dispatcher の作り直し）の後の tick でも root は増えない。
fn assert_next_tick_launches(w: &mut HumanOpsWorld, outcome: &str, version: i64) {
    w.tick();
    assert_eq!(
        w.launched_outcomes(),
        vec![vec![outcome.to_owned()]],
        "decisions: {:?}",
        w.decisions()
            .iter()
            .map(|d| (&d.validation, &d.proposal_json))
            .collect::<Vec<_>>()
    );
    let roots = w.roots();
    assert_eq!(roots.len(), 1, "one root");
    assert_eq!(
        w.root_versions().get(&roots[0].to_string()).copied(),
        Some(version),
        "the root captures the approved roadmap version"
    );
    w.restart();
    w.tick();
    assert_eq!(w.roots().len(), 1, "no duplicate root after a restart");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goal_loop_human_ops_e2e_roadmap_revision_approve_and_reject() {
    // 承認: 人が版 2 を承認すると、次の tick は版 2 の Outcome（o2）で判定する。
    let Some(mut w) = with_v2_proposed().await else {
        return;
    };
    let row = decide(&w, 2, "approve").await;
    assert_eq!(row["status"], "approved", "{row}");
    assert_eq!(approved_version(&w).await, 2);
    assert_eq!(version_status(&w, 1).await.as_deref(), Some("superseded"));
    assert_next_tick_launches(&mut w, "o2", 2);

    // 却下: 別の案件で人が版 2 を却下すると、次に判定する tick は版 1 の Outcome（o1）のまま判定する。却下は方針を
    // 変えないので human_epoch を進めず（`post_decide` は承認のときだけ進める）、却下だけでは controller は起きない。
    // 次の判定は人の `POST …/controller/wake`（Web・CoS と同じ API）で求める。
    let Some(mut w) = with_v2_proposed().await else {
        return;
    };
    let row = decide(&w, 2, "reject").await;
    assert_eq!(row["status"], "rejected", "{row}");
    assert_eq!(approved_version(&w).await, 1);
    w.tick();
    assert!(
        w.decisions().is_empty(),
        "a rejection alone does not wake the controller"
    );
    let r = w
        .human(
            "POST",
            &w.project_path("/controller/wake"),
            json!({"external_ref": "roadmap-v2-rejected", "note": "却下の後の判定を求める",
                   "idempotency_key": "reject-1"}),
        )
        .await;
    assert!(
        r.status == 200 || r.status == 201,
        "wake: {} {}",
        r.status,
        r.body
    );
    assert_next_tick_launches(&mut w, "o1", 1);
}
