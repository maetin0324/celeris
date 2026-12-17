//! ADR 2026-12-16-objective-decision-loop D5・付記 A12-5・A12-6 の通し試験: CoS が resolve API で人（`to = human`）に回した
//! 通常の質問 2 件（`daily`）と期限の迫った 1 件（`immediate`）、外部の運用者（`to = operator`）に回した 1 件が、
//! daemon の notifier の tick（`support/notifier.rs`）で 127.0.0.1 の偽 webhook へどう届くかを確かめる。
//! immediate だけが次の tick で届き、daily の 2 件は集約の時刻の後に 1 通で届き、次の集約では何も届かない。operator の件は
//! outbox の行を作らず、`GET /api/v1/inbox/items` の `route = operator` だけで外部の運用者に見える（人と運用者に二重に届かない）。
//! notifier の時計は引数で渡し（集約の時刻は `[notify] digest_schedule` の既定 = 毎日 0 時 UTC）、実時間を待たない。LLM を呼ばない。
use std::net::SocketAddr;

use celeris::Config;
use serde_json::{Value, json};
use task_core::chat::ChatOpenThreadRequest;
use task_core::chat::triage::CosTriageSource;
use task_core::{DaemonMode, InstanceRole, NotificationKind, SharedRole, SqliteStore, Task};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::cos_chat_triage_scenarios::{config, question_task, view};
use crate::notifier::Notifier;
use crate::notify::SendBatch;
use crate::webhook::{Hook, hook};

const TOKEN: &str = "decision-loop-question-token";

struct Env {
    dir: tempfile::TempDir,
    store: SqliteStore,
    hook: Hook,
    base: String,
    _daemon_tx: tokio::sync::watch::Sender<Option<task_ops::daemon::DaemonSnapshot>>,
}

/// 本番と同じ `celeris::api_settings` で組んだ API を 127.0.0.1 の空き port で動かす（daemon の tick は回さない）。
async fn env() -> Env {
    let dir = tempfile::tempdir().expect("dir");
    let home = dir.path();
    std::fs::create_dir_all(home.join("ws")).expect("ws");
    std::fs::write(home.join("api.token"), format!("{TOKEN}\n")).expect("token");
    std::fs::write(
        home.join("config.toml"),
        r#"
db = "celeris.sqlite3"
workspace_root = "ws"

[api]
listen = "127.0.0.1:0"

[[api.tokens]]
principal = "operator:test"
token_file = "api.token"

[selfdeploy]
releases_dir = "releases"
repo = "repo"
detach = "inline"
"#,
    )
    .expect("config");
    let config = Config::load(&home.join("config.toml")).expect("load");
    let store = SqliteStore::open(&config.db.path).expect("store");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr: SocketAddr = listener.local_addr().expect("addr");
    let settings = celeris::api_settings(
        &config,
        addr,
        vec![task_api::ApiToken::new(
            task_api::Principal::Human {
                name: "test".into(),
            },
            TOKEN,
        )],
        "01J00000000000000000000000".to_string(),
        "2026-12-17T00:00:00Z".to_string(),
        None,
        "dev".to_string(),
        DaemonMode::Normal,
        SharedRole::new(InstanceRole::Active),
        None,
    );
    let (daemon_tx, daemon_rx) = tokio::sync::watch::channel(None);
    let state = task_api::ApiState::new(settings, daemon_rx).expect("state");
    tokio::spawn(task_api::serve_with_listener(
        listener,
        state,
        std::future::pending::<()>(),
    ));
    Env {
        dir,
        store,
        hook: hook().await,
        base: format!("http://{addr}/api/v1"),
        _daemon_tx: daemon_tx,
    }
}

impl Env {
    fn db(&self) -> std::path::PathBuf {
        self.dir.path().join("celeris.sqlite3")
    }

    /// `GET /api/v1/inbox/items` の `question-<task>` の件。
    async fn inbox_item(&self, task: &Task) -> Value {
        let body: Value = reqwest::Client::new()
            .get(format!("{}/inbox/items", self.base))
            .header("authorization", format!("Bearer {TOKEN}"))
            .send()
            .await
            .expect("get")
            .json()
            .await
            .expect("json");
        body["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|i| i["id"] == format!("question-{}", task.id))
            .cloned()
            .expect("inbox item")
    }

    /// dispatcher の取り込みと同じ鍵 `(kind, id, created_at)` で受信箱の待ちを CoS の item にする: `(item, revision)`。
    async fn ingest(&self, task: &Task) -> (String, String) {
        let listed = self.inbox_item(task).await;
        let revision = listed["created_at"]
            .as_str()
            .expect("created_at")
            .to_owned();
        let source = CosTriageSource {
            source_kind: "question".into(),
            source_key: format!("question-{}", task.id),
            source_revision: revision.clone(),
            source_event_id: None,
            operation_id: None,
            summary: task.title.clone(),
            detail: String::new(),
            policy_version: "1".into(),
            task_id: None,
        };
        self.store
            .cos_triage_ingest_batch(
                "events",
                &task.id.to_string(),
                &[source],
                OffsetDateTime::now_utc(),
            )
            .expect("ingest");
        let item = rusqlite::Connection::open(self.db())
            .expect("db")
            .query_row(
                "SELECT id FROM cos_inbox_items WHERE source_key=?1",
                [format!("question-{}", task.id)],
                |r| r.get(0),
            )
            .expect("item");
        (item, revision)
    }

    /// 統括の thread の CoS の triage run（偽。LLM を呼ばない）が取り込んだ item を claim し、その run の credential を返す。
    fn cos_bearer(&self) -> String {
        let now = OffsetDateTime::now_utc();
        let thread = self
            .store
            .cos_thread_open(&ChatOpenThreadRequest { project_id: None }, now)
            .expect("general thread")
            .thread
            .id;
        self.store
            .cos_triage_claim(&thread, "run-question", now)
            .expect("claim")
            .expect("claimed");
        let bearer = task_api::cos::issue_run_bearer(
            &self.store,
            &thread,
            "run-question",
            Duration::hours(1),
        )
        .expect("issue");
        self.store
            .chat_run_record_policy("run-question", "1", "test")
            .expect("policy");
        bearer
    }

    async fn resolve(&self, bearer: &str, item: &(String, String), escalation: Value) {
        let resp = reqwest::Client::new()
            .post(format!("{}/cos/inbox/{}/resolve", self.base, item.0))
            .bearer_auth(bearer)
            .json(&json!({
                "idempotency_key": format!("resolve-{}", item.0),
                "expected_revision": item.1,
                "outcome": "escalate",
                "reason": "人が決める件",
                "policy_version": "1",
                "escalation": escalation,
            }))
            .send()
            .await
            .expect("resolve");
        let status = resp.status().as_u16();
        let text = resp.text().await.expect("body");
        assert_eq!(status, 200, "{}: {text}", item.0);
    }

    /// daemon の notifier の 1 tick（1 通まで）。
    async fn tick(&self, now: OffsetDateTime) -> Option<SendBatch> {
        let pending = self.store.notification_pending().expect("pending");
        let notifier = Notifier {
            store: &self.store,
            db: &self.db(),
            view: &view(self.dir.path()),
            config: &config(),
            url: &self.hook.url,
        };
        notifier.tick(&pending, now).await
    }

    fn posts(&self) -> Vec<String> {
        self.hook.bodies.lock().expect("bodies").clone()
    }

    /// item の outbox の行（無ければ `None`）。
    fn row(&self, item: &str) -> Option<(String, OffsetDateTime)> {
        let conn = rusqlite::Connection::open(self.db()).expect("db");
        conn.query_row(
            "SELECT n.id,n.created_at FROM cos_notification_routes r JOIN notifications n \
             ON n.id=r.notification_id WHERE r.item_id=?1",
            [item],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .ok()
        .map(|(id, at)| {
            (
                id,
                OffsetDateTime::parse(&at, &Rfc3339).expect("created_at"),
            )
        })
    }
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).expect("rfc3339")
}

/// 必須欄の揃った `to = human` の packet（A12-4）。選択肢は質問の待ちの `answer`。
fn human(task: &Task, urgency: &str, deadline: OffsetDateTime) -> Value {
    let title = &task.title;
    json!({
        "to": "human",
        "summary": format!("{title}の可否"),
        "background": format!("{title}の経緯と根拠"),
        "on_answer": format!("{title}の答えの後の動き"),
        "objective_key": "goal:question-e2e",
        "decide_now_reason": format!("{title}を今決める理由"),
        "deadline_at": rfc3339(deadline),
        "on_no_answer": "hold",
        "urgency": urgency,
        "options": [
            {"key": "answer", "label": "答える", "consequence": format!("{title}が進む")},
        ],
        "reserved_options": ["answer"],
        "recommended": "answer",
        "recommendation_reason": format!("{title}を推す理由"),
        "web_path": format!("/tasks/{}", task.id),
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn decision_loop_question_end_to_end_daily_immediate_operator() {
    let env = env().await;
    let daily_a = question_task(&env.store, "日次の質問 A");
    let daily_b = question_task(&env.store, "日次の質問 B");
    let urgent = question_task(&env.store, "期限の迫った質問");
    let ops = question_task(&env.store, "運用者の件");
    let mut items = Vec::new();
    for task in [&daily_a, &daily_b, &urgent, &ops] {
        items.push(env.ingest(task).await);
    }
    let bearer = env.cos_bearer();
    let now = OffsetDateTime::now_utc();
    env.resolve(
        &bearer,
        &items[0],
        human(&daily_a, "daily", now + Duration::days(3)),
    )
    .await;
    env.resolve(
        &bearer,
        &items[1],
        human(&daily_b, "daily", now + Duration::days(3)),
    )
    .await;
    env.resolve(
        &bearer,
        &items[2],
        human(&urgent, "immediate", now + Duration::hours(2)),
    )
    .await;
    let mut operator = human(&ops, "daily", now + Duration::days(3));
    operator["to"] = json!("operator");
    operator
        .as_object_mut()
        .expect("object")
        .remove("reserved_options");
    env.resolve(&bearer, &items[3], operator).await;

    // operator の件は outbox の行を作らず、受信箱の route = operator だけで見える。
    assert!(
        env.row(&items[3].0).is_none(),
        "operator matters are not sent"
    );
    let op = env.inbox_item(&ops).await;
    assert_eq!(op["route"], "operator", "{op}");
    assert!(op["urgency"].is_null() && op["digest_at"].is_null(), "{op}");
    let (urgent_row, _) = env.row(&items[2].0).expect("immediate row");
    let (a_row, a_created) = env.row(&items[0].0).expect("daily row A");
    let (b_row, b_created) = env.row(&items[1].0).expect("daily row B");
    let schedule: task_core::cron::CronSchedule =
        config().digest_schedule.parse().expect("schedule");
    let fire = |at| {
        task_core::notify::next_digest_at(&schedule, at)
            .expect("next")
            .expect("fires")
    };
    let digest = fire(a_created).max(fire(b_created));
    let a = env.inbox_item(&daily_a).await;
    assert_eq!(a["route"], "escalation", "{a}");
    assert_eq!(a["urgency"], "daily", "{a}");
    assert_eq!(a["digest_at"], rfc3339(fire(a_created)), "{a}");
    let u = env.inbox_item(&urgent).await;
    assert_eq!(u["urgency"], "immediate", "{u}");
    assert!(u["digest_at"].is_null(), "{u}");

    // immediate だけが次の tick で届く。daily は集約の時刻まで待つ。
    let first = env.tick(now).await.expect("the immediate question");
    assert_eq!(first.ids.len(), 1);
    assert_eq!(first.ids[0].to_string(), urgent_row);
    assert!(env.tick(now).await.is_none(), "daily waits for the digest");
    assert_eq!(env.posts().len(), 1);

    // 集約の時刻の後に daily の 2 件が 1 通で届く。
    let second = env.tick(digest).await.expect("the digest");
    let mut sent: Vec<String> = second.ids.iter().map(ToString::to_string).collect();
    sent.sort();
    let mut want = vec![a_row, b_row];
    want.sort();
    assert_eq!(sent, want, "both daily questions in one message");
    let posts = env.posts();
    assert_eq!(posts.len(), 2);
    assert!(
        posts[1].contains("日次の質問 A") && posts[1].contains("日次の質問 B"),
        "{}",
        posts[1]
    );
    // 次の集約では何も届かない（同じ件が 2 回届かない）。運用者の件はどの通にも入らない。
    assert!(env.tick(digest).await.is_none());
    assert!(env.tick(digest + Duration::days(1)).await.is_none());
    assert_eq!(env.posts().len(), 2);
    assert!(env.posts().iter().all(|p| !p.contains("運用者の件")));
    let a = env.inbox_item(&daily_a).await;
    assert_eq!(a["route"], "escalation", "{a}");
    assert!(a["digest_at"].is_null(), "sent: {a}");
    let rows: i64 = rusqlite::Connection::open(env.db())
        .expect("db")
        .query_row(
            "SELECT COUNT(*) FROM notifications WHERE kind=?1",
            [NotificationKind::CosEscalation.as_str()],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(
        rows, 3,
        "one outbox row per human question, none for the operator"
    );
}
