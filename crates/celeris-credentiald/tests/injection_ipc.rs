//! ADR-0109 D1〜D3: injection-only IPC の照合順・拒否コード・receipt。
//!
//! 実 socket（`injection.sock`、実 SO_PEERCRED、実 SCM_RIGHTS、実 SOCK_SEQPACKET の sink FD）で試す。
//! 隔離の admission だけは試験 feature の `SameUidHarnessFacts`（与えた事実を verify_isolation に通す）で、
//! production の `Attested` がこの host で `isolation_required` になることも別に確かめる。
//! 受付の並行（最初の要求の待ちは接続ごと、照合は 1 本の thread、待てる接続は 8 まで）は
//! ADR 2026-11-11-credentiald-passed-stream-wait D4・D5 の `concurrent_first_request_` の試験で確かめる。
use celeris_credentiald::{
    AuthorizedLeaseContext, Broker, CredentialPolicy, CredentialProvider, CredentialRef, Error,
    LeaseRequest, ManualProvider, ProviderCapabilities, SecretEnvelope,
    injection_ipc::{
        self, Admission, AuthSectionRegistration, CdpSink, Field, IO_TIMEOUT, InjectionReply,
        InjectionRequest, InjectionService, LiveRegistry, LiveSessionRegistration, PeerCred,
        SinkFailed, UsernameTarget, process_start,
    },
    ipc,
};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use task_core::browser_isolation::{
    CdpEndpoint, IsolationViolation, Namespace, RuntimeFacts, collect_runtime_facts,
    verify_isolation,
};
use tempfile::TempDir;

const SENTINEL: &str = "SENTINEL-INJECT-3f9a1c7e5b2d4a60";
const ORIGIN: &str = "https://login.example.test";
const TARGET: &str = "TARGET-A";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

struct Counting {
    calls: AtomicUsize,
}
impl CredentialProvider for Counting {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            manual_registration: false,
            interactive_unlock: false,
            totp: false,
            revoke: true,
        }
    }
    fn resolve(
        &self,
        _: &CredentialRef,
        _: &AuthorizedLeaseContext,
    ) -> Result<SecretEnvelope, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(SecretEnvelope {
            username: "user@example.test".into(),
            password: SENTINEL.into(),
        })
    }
    fn revoke(&self, _: &str) -> Result<(), Error> {
        Ok(())
    }
}

/// 試験の事実: 違反が SameUid だけ（`unisolated-` の session は root が書込み可）。
fn facts(session_id: &str, _pid: i32) -> RuntimeFacts {
    RuntimeFacts {
        session_id: session_id.into(),
        host_uid: 1000,
        runtime_uid: 1000,
        userns_owner_uid: Some(1001),
        namespaces: BTreeSet::from([
            Namespace::User,
            Namespace::Pid,
            Namespace::Net,
            Namespace::Mount,
            Namespace::Ipc,
            Namespace::Uts,
        ]),
        root_readonly: !session_id.starts_with("unisolated-"),
        writable_mounts: vec!["/session".into()],
        visible_paths: vec![],
        cdp: CdpEndpoint::Pipe,
        no_new_privs: true,
        capabilities_dropped: true,
        pgid: 4242,
    }
}

struct Fx {
    root: TempDir,
    broker: Arc<Broker>,
    provider: Arc<Counting>,
    runtime: Vec<Child>,
}

impl Drop for Fx {
    fn drop(&mut self) {
        for c in &mut self.runtime {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Fx {
    fn new(admission: Admission) -> Self {
        Self::serve(admission, None)
    }
    /// production の `serve_attested`（設定上の launcher UID 付き）で起動する。
    fn attested(launcher_uid: u32) -> Self {
        Self::serve(Admission::Attested, Some(launcher_uid))
    }
    fn serve(admission: Admission, launcher_uid: Option<u32>) -> Self {
        let root = short_tempdir().expect("tempdir");
        for d in ["config", "data", "run"] {
            let p = root.path().join(d);
            fs::create_dir(&p).expect("mkdir");
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).expect("chmod");
        }
        let manual = ManualProvider::open(
            root.path().join("config/keys"),
            root.path().join("data/vault"),
        )
        .expect("open");
        manual.initialize_key().expect("init");
        let mut broker = Broker::new(manual, root.path().join("data/audit")).expect("broker");
        let provider = Arc::new(Counting {
            calls: AtomicUsize::new(0),
        });
        broker
            .add_provider("counting".into(), provider.clone())
            .expect("provider");
        let broker = Arc::new(broker);
        let b = Arc::clone(&broker);
        let run = root.path().join("run");
        thread::spawn(move || match (admission, launcher_uid) {
            (Admission::Attested, Some(uid)) => {
                ipc::serve_attested(b, &run, vec![std::process::id()], Some(uid))
            }
            _ => ipc::serve_with(b, &run, vec![std::process::id()], admission),
        });
        let fx = Self {
            root,
            broker,
            provider,
            runtime: Vec::new(),
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if fx.sock("injection.sock").exists() && fx.sock("control.sock").exists() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for fixture readiness"
            );
            thread::sleep(Duration::from_millis(10));
        }
        fx
    }
    fn sock(&self, name: &str) -> PathBuf {
        self.root.path().join("run/celeris-credentiald").join(name)
    }
    fn calls(&self) -> usize {
        self.provider.calls.load(Ordering::SeqCst)
    }
    fn grant(&self, session_id: &str, key: &str, ttl: u64) -> String {
        self.grant_with(session_id, key, ttl, Some("input[name=password]"))
    }
    /// `selector` が `None` なら管理者 selector の無い（旧い）policy で grant する。
    fn grant_with(&self, session_id: &str, key: &str, ttl: u64, selector: Option<&str>) -> String {
        self.grant_full(session_id, key, ttl, selector, None)
    }
    fn grant_full(
        &self,
        session_id: &str,
        key: &str,
        ttl: u64,
        selector: Option<&str>,
        username_selector: Option<&str>,
    ) -> String {
        let policy = CredentialPolicy {
            policy_id: "site-1".into(),
            revision: 1,
            exact_origin: ORIGIN.into(),
            task_id: "task-1".into(),
            max_ttl_seconds: 60,
            require_approval: true,
            allow_persistence: false,
            login_url: selector.map(|_| format!("{ORIGIN}/login")),
            password_selector: selector.map(str::to_owned),
            submit_selector: None,
            username_selector: username_selector.map(str::to_owned),
            post_login: None,
            consent: None,
        };
        self.broker
            .grant(LeaseRequest {
                reference: CredentialRef {
                    credential_id: "login-1".into(),
                    provider: "counting".into(),
                    policy_id: "site-1".into(),
                },
                policy,
                credential_revision: 1,
                task_id: "task-1".into(),
                run_id: "run-1".into(),
                session_id: session_id.into(),
                approval_id: "approval-1".into(),
                approved_by: "human-1".into(),
                policy_hash: "hash-1".into(),
                idempotency_key: key.into(),
                ttl_seconds: ttl,
                approval_expires_at: now() + 100,
                session_expires_at: now() + 100,
            })
            .expect("grant")
            .lease_id
    }
    fn child(&mut self) -> (u32, u64) {
        let c = Command::new("sleep").arg("30").spawn().expect("sleep");
        let pid = c.id();
        self.runtime.push(c);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let start = loop {
            if let Some(start) = process_start(pid) {
                break start;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for fixture readiness"
            );
            thread::sleep(Duration::from_millis(5));
        };
        (pid, start)
    }
    fn control(&self, v: serde_json::Value) -> Option<String> {
        let reply = ipc::call(&self.sock("control.sock"), v.to_string().as_bytes()).expect("ctl");
        if reply.success { None } else { reply.code }
    }
    /// controller = この試験 process、runtime = 生きている子 process。
    fn live(&mut self, session_id: &str) -> u32 {
        let me = std::process::id();
        let (rt, rt_start) = self.child();
        let r = self.control(serde_json::json!({
            "op": "register_live_session",
            "session_id": session_id,
            "controller_pid": me,
            "controller_start": process_start(me).expect("self start"),
            "runtime_pid": rt,
            "runtime_start": rt_start,
        }));
        assert_eq!(r, None);
        rt
    }
    fn open(&self, session_id: &str, section: &str, lease: &str) {
        let r = self.control(serde_json::json!({
            "op": "open_auth_section",
            "session_id": session_id,
            "auth_section_id": section,
            "lease_id": lease,
            "exact_origin": ORIGIN,
            "cdp_target_id": TARGET,
        }));
        assert_eq!(r, None);
    }
    fn journal(&self) -> String {
        fs::read_to_string(self.root.path().join("data/audit/journal.jsonl")).unwrap_or_default()
    }
}

fn request(session_id: &str, section: &str, lease: &str) -> InjectionRequest {
    InjectionRequest {
        v: 1,
        request_id: "01J0000000000000000000REQ1".into(),
        session_id: session_id.into(),
        cdp_target_id: TARGET.into(),
        cdp_session_id: Some("CDPSESSION1".into()),
        frame_id: "FRAME-1".into(),
        loader_id: "LOADER-1".into(),
        frame_chain: vec![ORIGIN.into()],
        redirect_chain: vec![ORIGIN.into()],
        selector: "input[name=password]".into(),
        object_id: "-4611686018427387903.1.7".into(),
        field: Field::Password,
        input_type: "password".into(),
        auth_section_id: section.into(),
        lease_id: lease.into(),
        cdp_command_id: 900_001,
        username: None,
    }
}

const USER_SELECTOR: &str = "input[name=j_username]";
const USER_OBJECT: &str = "-4611686018427387903.1.9";

/// ADR 2026-10-09 credential username / post-login D1-3: username 欄を伴う v2 の要求。
fn pair_request(session_id: &str, section: &str, lease: &str) -> InjectionRequest {
    let mut req = request(session_id, section, lease);
    req.v = injection_ipc::PAIR_REQUEST_VERSION;
    req.username = Some(UsernameTarget {
        selector: USER_SELECTOR.into(),
        object_id: USER_OBJECT.into(),
        input_type: "text".into(),
    });
    req
}

type Mutate = Box<dyn Fn(&mut InjectionRequest)>;

fn seqpacket() -> (OwnedFd, OwnedFd) {
    let mut fds = [0; 2];
    let rc = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    assert_eq!(rc, 0);
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

/// 試験用の CDP mux: broker の frame を 1 本受け、`verdict` を返す。frame が来なければ None。
fn mux(end: OwnedFd, verdict: &'static str) -> thread::JoinHandle<Option<Vec<u8>>> {
    thread::spawn(move || {
        let mut buf = vec![0u8; 65536];
        let n = unsafe { libc::recv(end.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return None;
        }
        buf.truncate(n as usize);
        let frame: serde_json::Value =
            serde_json::from_slice(buf.strip_suffix(&[0]).unwrap_or(&buf)).expect("frame json");
        let id = frame["id"].as_u64().expect("id");
        let reply = serde_json::json!({"id": id, "result": {"result": {"type": "string", "value": verdict}}})
            .to_string();
        unsafe { libc::send(end.as_raw_fd(), reply.as_ptr().cast(), reply.len(), 0) };
        Some(buf)
    })
}

/// 要求を送る。応答の生 byte 列と、sink に届いた frame を返す。
fn inject_raw(
    fx: &Fx,
    body: &[u8],
    verdict: &'static str,
    fds: usize,
) -> (Vec<u8>, Option<Vec<u8>>) {
    inject_raw_at(&fx.sock("injection.sock"), body, verdict, fds)
}

/// [`inject_raw`] を `socket` に送る。
fn inject_raw_at(
    socket: &Path,
    body: &[u8],
    verdict: &'static str,
    fds: usize,
) -> (Vec<u8>, Option<Vec<u8>>) {
    let (broker_end, mux_end) = seqpacket();
    let handle = mux(mux_end, verdict);
    let raw_fds: Vec<i32> = (0..fds).map(|_| broker_end.as_raw_fd()).collect();
    let raw = injection_ipc::call_raw(socket, body, &raw_fds).expect("call");
    drop(broker_end);
    (raw, handle.join().expect("mux"))
}

fn inject(fx: &Fx, req: &InjectionRequest) -> (InjectionReply, Vec<u8>, Option<Vec<u8>>) {
    let body = serde_json::to_vec(req).expect("json");
    let (raw, frame) = inject_raw(fx, &body, "ok", 1);
    let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
    (reply, raw, frame)
}

fn code(fx: &Fx, req: &InjectionRequest) -> String {
    let (reply, raw, frame) = inject(fx, req);
    assert!(!reply.ok, "unexpected success");
    assert!(reply.receipt.is_none());
    assert!(frame.is_none(), "denied request must not reach the sink");
    assert!(!String::from_utf8_lossy(&raw).contains(SENTINEL));
    reply.code.expect("code")
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn success_reply_is_receipt_only_and_secret_reaches_only_the_sink() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    let (reply, raw, frame) = inject(&fx, &request("sess-1", "auth-1", &lease));
    assert!(reply.ok, "{:?}", reply.code);
    assert_eq!(fx.calls(), before + 1);
    let receipt = reply.receipt.expect("receipt");
    assert_eq!(receipt.lease_id, lease);
    assert_eq!(receipt.auth_section_id, "auth-1");
    assert_eq!(receipt.session_id, "sess-1");
    assert_eq!(receipt.cdp_target_id, TARGET);
    assert_eq!(receipt.frame_id, "FRAME-1");
    assert_eq!(receipt.loader_id, "LOADER-1");
    assert_eq!(receipt.field, Field::Password);
    // 応答の byte 列に秘密・object id・selector が無い。
    assert!(!contains(&raw, SENTINEL));
    assert!(!contains(&raw, "-4611686018427387903.1.7"));
    assert!(!contains(&raw, "input[name=password]"));
    // 秘密は sink の 1 frame にだけ乗る（Runtime.callFunctionOn、予約 id、flatten session）。
    let frame = frame.expect("frame");
    assert!(contains(&frame, SENTINEL));
    let f: serde_json::Value =
        serde_json::from_slice(frame.strip_suffix(&[0]).unwrap_or(&frame)).expect("frame");
    assert_eq!(f["id"], 900_001);
    assert_eq!(f["method"], "Runtime.callFunctionOn");
    assert_eq!(f["sessionId"], "CDPSESSION1");
    assert_eq!(f["params"]["objectId"], "-4611686018427387903.1.7");
    assert_eq!(f["params"]["arguments"][0]["value"], ORIGIN);
    assert_eq!(f["params"]["arguments"][1]["value"], 0);
    assert_eq!(f["params"]["returnByValue"], true);
    // audit には非秘密の記録だけ。
    let journal = fx.journal();
    assert!(journal.contains("\"decision_code\":\"injected\""));
    assert!(journal.contains("\"admission\":\"same_uid_harness\""));
    assert!(!journal.contains(SENTINEL));
    // lease は単回: 同じ lease の再使用は lease_used、provider は呼ばれず sink に 2 本目は無い。
    let before = fx.calls();
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "lease_used"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn username_goes_only_into_text_or_email_inputs() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let mut req = request("sess-1", "auth-1", &lease);
    req.field = Field::Username;
    req.input_type = "password".into();
    assert_eq!(code(&fx, &req), "redisplay_field");
    req.input_type = "email".into();
    let (reply, raw, frame) = inject(&fx, &req);
    assert!(reply.ok, "{:?}", reply.code);
    assert!(!contains(&raw, "user@example.test"));
    assert!(contains(&frame.expect("frame"), "user@example.test"));
}

#[test]
fn non_injector_peers_are_rejected_without_provider_or_lease_use() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    // controller は別 process（この試験 process は worker として接続する）。
    let (other, other_start) = fx.child();
    let (rt, rt_start) = fx.child();
    let r = fx.control(serde_json::json!({
        "op": "register_live_session", "session_id": "sess-1",
        "controller_pid": other, "controller_start": other_start,
        "runtime_pid": rt, "runtime_start": rt_start,
    }));
    assert_eq!(r, None);
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "injection_worker_not_allowed"
    );
    // 別 session の controller（自分は sess-2 の controller）も sess-1 には注入できない。
    fx.live("sess-2");
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "injection_worker_not_allowed"
    );
    assert_eq!(fx.calls(), before);
    // lease は消費されていない: 正しい controller に登録し直すと成功する。
    assert_eq!(
        fx.control(serde_json::json!({"op": "unregister_live_session", "session_id": "sess-1"})),
        None
    );
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let (reply, _, _) = inject(&fx, &request("sess-1", "auth-1", &lease));
    assert!(reply.ok, "{:?}", reply.code);
}

#[test]
fn peer_with_another_uid_is_rejected() {
    let fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let service = InjectionService::new(
        Arc::clone(&fx.broker),
        Arc::new(LiveRegistry::default()),
        Admission::SameUidHarnessFacts(facts),
    );
    struct NoSink;
    impl CdpSink for NoSink {
        fn exchange(&mut self, _: &[u8]) -> Result<Vec<u8>, SinkFailed> {
            panic!("sink must not be reached")
        }
    }
    let body = serde_json::to_vec(&request("sess-1", "auth-1", "lease-1")).expect("json");
    let peer = PeerCred {
        uid: unsafe { libc::geteuid() } + 1,
        pid: std::process::id(),
    };
    let reply = service.handle(peer, &body, &mut NoSink);
    assert_eq!(reply.code.as_deref(), Some("peer_uid_mismatch"));
    assert_eq!(fx.calls(), 0);
}

#[test]
fn unregistered_and_ended_sessions_are_rejected() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    let before = fx.calls();
    // どの session の controller でもない peer。
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "injection_worker_not_allowed"
    );
    // 別 session の controller が未登録の session を指す。
    fx.live("sess-other");
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "session_not_live"
    );
    // 登録はあるが runtime が終了済み。
    let rt = fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    for c in &mut fx.runtime {
        if c.id() == rt {
            c.kill().expect("kill");
            c.wait().expect("wait");
        }
    }
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "session_not_live"
    );
    // 登録解除後。
    assert_eq!(
        fx.control(serde_json::json!({"op": "unregister_live_session", "session_id": "sess-1"})),
        None
    );
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "session_not_live"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn isolation_is_verified_by_the_broker() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("unisolated-1", "k1", 60);
    fx.live("unisolated-1");
    fx.open("unisolated-1", "auth-1", &lease);
    let before = fx.calls();
    assert_eq!(
        code(&fx, &request("unisolated-1", "auth-1", &lease)),
        "isolation_required"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn credential_injection_sameuid_rejected_in_production() {
    // Attested は /proc から事実を採り直す。子 process は host と同じ namespace・UID なので必ず拒否。
    let mut fx = Fx::new(Admission::Attested);
    let lease = fx.grant("sess-1", "k1", 60);
    let runtime_pid = fx.live("sess-1") as i32;
    let pgid = unsafe { libc::getpgid(runtime_pid) };
    assert!(pgid > 0);
    let runtime_facts = collect_runtime_facts("sess-1", runtime_pid, pgid).expect("runtime facts");
    assert_eq!(runtime_facts.host_uid, runtime_facts.runtime_uid);
    assert!(
        verify_isolation(&runtime_facts)
            .unwrap_err()
            .contains(&IsolationViolation::SameUid)
    );
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "isolation_required"
    );
    assert_eq!(fx.calls(), before);
    assert!(fx.journal().contains("\"admission\":\"attested\""));
}

#[test]
fn credential_injection_requires_a_verified_launcher_proof_in_production() {
    // ADR-0138 D-L: launcher UID を設定した本番 Attested でも、証明なし・検証失敗（SameUid の
    // 子 process に結び付いた証明）はどちらも拒否し、provider を呼ばず lease を消費しない。
    let mut fx = Fx::attested(unsafe { libc::geteuid() } + 500);
    let lease = fx.grant("sess-1", "k1", 60);
    let runtime_pid = fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    // 1. 証明なし。
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "isolation_required"
    );
    // 2. 証明の結び付け: 未登録 session・他 session の証明は拒否、1 回だけ受ける。
    let attach = |session: &str, proof_session: &str| {
        fx.control(serde_json::json!({
            "op": "attach_launcher_proof",
            "session_id": session,
            "instance_id": "launcher-1",
            "peer_uid": unsafe { libc::geteuid() } + 500,
            "proof": {
                "session_id": proof_session,
                "instance_id": "launcher-1",
                "pid": runtime_pid,
                "starttime": process_start(runtime_pid).expect("runtime start"),
                "ns_owner_uid": unsafe { libc::geteuid() } + 1,
                "launcher_uid": unsafe { libc::geteuid() } + 500,
                "isolation_ok": true,
            },
        }))
    };
    assert_eq!(
        attach("sess-9", "sess-9").as_deref(),
        Some("session_not_live")
    );
    assert_eq!(
        attach("sess-1", "sess-2").as_deref(),
        Some("invalid_request")
    );
    assert_eq!(attach("sess-1", "sess-1"), None);
    assert_eq!(
        attach("sess-1", "sess-1").as_deref(),
        Some("invalid_request")
    );
    // 3. 証明はあるが runtime が SameUid・非隔離なので検証に失敗する。
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "isolation_required"
    );
    assert_eq!(fx.calls(), before);
    assert!(fx.journal().contains("\"admission\":\"attested\""));
    assert!(!fx.journal().contains("\"decision_code\":\"injected\""));
}

#[test]
fn target_origin_and_field_mismatches_are_rejected() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    let base = request("sess-1", "auth-1", &lease);
    let cases: Vec<(&str, Mutate)> = vec![
        (
            "target_mismatch",
            Box::new(|r| r.cdp_target_id = "TARGET-OOPIF".into()),
        ),
        ("empty_frame_chain", Box::new(|r| r.frame_chain.clear())),
        (
            "cross_origin_frame",
            Box::new(|r| r.frame_chain = vec![ORIGIN.into(), "https://evil.example.test".into()]),
        ),
        (
            "cross_origin_frame",
            Box::new(|r| r.frame_chain = vec!["https://evil.example.test".into(), ORIGIN.into()]),
        ),
        (
            "redirected",
            Box::new(|r| {
                r.redirect_chain = vec!["https://evil.example.test".into(), ORIGIN.into()]
            }),
        ),
        (
            "redisplay_field",
            Box::new(|r| r.input_type = "text".into()),
        ),
        (
            "auth_section_mismatch",
            Box::new(|r| r.auth_section_id = "auth-2".into()),
        ),
        ("unsupported_version", Box::new(|r| r.v = 3)),
        ("invalid_request", Box::new(|r| r.v = 2)),
    ];
    for (want, mutate) in cases {
        let mut req = base.clone();
        mutate(&mut req);
        assert_eq!(code(&fx, &req), want);
    }
    assert_eq!(fx.calls(), before);
    // どれも lease を消費していない。
    let (reply, _, _) = inject(&fx, &base);
    assert!(reply.ok, "{:?}", reply.code);
}

#[test]
fn auth_section_is_required_and_bound_to_its_lease() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    let other = fx.grant("sess-1", "k2", 60);
    fx.live("sess-1");
    let before = fx.calls();
    // 区間を開く前。
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "auth_section_required"
    );
    // 区間の lease と違う lease。
    fx.open("sess-1", "auth-1", &lease);
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &other)),
        "auth_section_mismatch"
    );
    // 区間を閉じた後。
    assert_eq!(
        fx.control(serde_json::json!({
            "op": "close_auth_section", "session_id": "sess-1", "auth_section_id": "auth-1"
        })),
        None
    );
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "auth_section_required"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn expired_revoked_and_foreign_leases_are_rejected() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let short = fx.grant("sess-1", "k1", 1);
    let revoked = fx.grant("sess-1", "k2", 60);
    let foreign = fx.grant("sess-9", "k3", 60);
    fx.broker.revoke(&revoked, "human-1").expect("revoke");
    fx.live("sess-1");
    let before = fx.calls();
    for (lease, want) in [
        (revoked.as_str(), "lease_invalid"),
        (foreign.as_str(), "other_session"),
        ("0000000000000000", "lease_invalid"),
    ] {
        fx.open("sess-1", "auth-1", lease);
        assert_eq!(code(&fx, &request("sess-1", "auth-1", lease)), want);
        fx.control(serde_json::json!({
            "op": "close_auth_section", "session_id": "sess-1", "auth_section_id": "auth-1"
        }));
    }
    thread::sleep(Duration::from_millis(2100));
    fx.open("sess-1", "auth-1", &short);
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &short)),
        "lease_expired"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn malformed_requests_and_missing_sink_are_rejected() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    let good = serde_json::to_value(request("sess-1", "auth-1", &lease)).expect("json");
    // 秘密・長さを混ぜた要求（deny_unknown_fields）。
    for extra in ["value", "length"] {
        let mut v = good.clone();
        v[extra] = serde_json::json!(SENTINEL);
        let (raw, frame) = inject_raw(&fx, v.to_string().as_bytes(), "ok", 1);
        let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
        assert_eq!(reply.code.as_deref(), Some("invalid_request"));
        assert!(frame.is_none());
        assert!(!contains(&raw, SENTINEL));
    }
    // sink FD が無い・2 本。
    for fds in [0, 2] {
        let (raw, frame) = inject_raw(&fx, good.to_string().as_bytes(), "ok", fds);
        let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
        assert_eq!(reply.code.as_deref(), Some("invalid_request"));
        assert!(frame.is_none());
    }
    assert_eq!(fx.calls(), before);
    assert!(!fx.journal().contains(SENTINEL));
    let (reply, _, _) = inject(&fx, &request("sess-1", "auth-1", &lease));
    assert!(reply.ok, "{:?}", reply.code);
}

#[test]
fn in_page_recheck_failure_is_target_changed_and_lease_stays_consumed() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let (raw, frame) = inject_raw(&fx, &body, "target_changed", 1);
    let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
    assert_eq!(reply.code.as_deref(), Some("target_changed"));
    assert!(frame.is_some());
    assert!(!contains(&raw, SENTINEL));
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "lease_used"
    );
}

#[test]
fn request_selector_must_equal_the_admin_policy_selector_before_lease_use() {
    // ADR-0110 D2 照合 3: 要求の selector は lease の policy 断面の管理者 selector と byte 一致でなければ
    // `selector_mismatch`。順 4（auth section）の後・順 5（lease 消費）の前なので lease も provider も使わない。
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant("sess-1", "k1", 60);
    fx.live("sess-1");
    let before = fx.calls();
    // 区間を開く前は順 4 が先に落ちる（照合順の確認）。
    let mut swapped = request("sess-1", "auth-1", &lease);
    swapped.selector = "#attacker".into();
    assert_eq!(code(&fx, &swapped), "auth_section_required");
    fx.open("sess-1", "auth-1", &lease);
    for other in [
        "#attacker",
        "input[name=password] ",
        "input[name=\"password\"]",
        "input",
    ] {
        let mut req = request("sess-1", "auth-1", &lease);
        req.selector = other.into();
        assert_eq!(code(&fx, &req), "selector_mismatch", "{other:?}");
    }
    // 空の selector は形式の段（順 0）で落ちる。
    let mut empty = request("sess-1", "auth-1", &lease);
    empty.selector = String::new();
    assert_eq!(code(&fx, &empty), "invalid_request");
    assert_eq!(fx.calls(), before);
    // 拒否の後も lease は未消費: 管理者 selector の要求は通る。
    let (reply, raw, _) = inject(&fx, &request("sess-1", "auth-1", &lease));
    assert!(reply.ok, "{:?}", reply.code);
    assert_eq!(fx.calls(), before + 1);
    assert!(!contains(&raw, "#attacker"));
    let journal = fx.journal();
    assert!(journal.contains("\"decision_code\":\"selector_mismatch\""));
}

#[test]
fn policy_without_admin_selector_cannot_inject() {
    // 旧い policy（login_url・password_selector 無し）でも grant はできるが、注入は固定拒否で lease は残る。
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant_with("sess-1", "k1", 60, None);
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &lease)),
        "trusted_selector_missing"
    );
    assert_eq!(fx.calls(), before);
}

#[test]
fn pair_injection_fills_username_and_password_in_one_frame_and_guards_only_the_password() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let lease = fx.grant_full(
        "sess-1",
        "k1",
        60,
        Some("input[name=password]"),
        Some(USER_SELECTOR),
    );
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &lease);
    let before = fx.calls();
    let (reply, raw, frame) = inject(&fx, &pair_request("sess-1", "auth-1", &lease));
    assert!(reply.ok, "{:?}", reply.code);
    assert_eq!(
        fx.calls(),
        before + 1,
        "one provider resolve for both fields"
    );
    assert_eq!(reply.receipt.expect("receipt").field, Field::Password);
    assert!(!contains(&raw, SENTINEL));
    assert!(!contains(&raw, "user@example.test"));
    assert!(!contains(&raw, USER_OBJECT));
    let frame = frame.expect("frame");
    let f: serde_json::Value =
        serde_json::from_slice(frame.strip_suffix(&[0]).unwrap_or(&frame)).expect("frame");
    assert_eq!(
        f["params"]["functionDeclaration"],
        injection_ipc::INJECT_PAIR_FUNCTION
    );
    assert_eq!(f["params"]["objectId"], "-4611686018427387903.1.7");
    let args = f["params"]["arguments"].as_array().expect("args");
    assert_eq!(args.len(), 5);
    assert_eq!(args[0]["value"], ORIGIN);
    assert_eq!(args[1]["value"], 0);
    assert_eq!(args[2], serde_json::json!({"objectId": USER_OBJECT}));
    assert_eq!(args[3]["value"], "user@example.test");
    assert_eq!(args[4]["value"], SENTINEL);
    // guard は password だけ（username は機密だが秘密ではない: A1）。
    let guard = celeris_credentiald::injection::RedisplayGuard::from_wire(
        reply.redisplay_guard.as_ref().expect("guard"),
    )
    .expect("guard wire");
    assert!(guard.exposes(&format!("x{SENTINEL}y")));
    assert!(!guard.exposes("student user@example.test is signed in"));
    let journal = fx.journal();
    assert!(journal.contains(USER_SELECTOR));
    assert!(!journal.contains("user@example.test"));
    assert!(!journal.contains(SENTINEL));
    // 単回 lease: 2 欄でも消費は 1 回、再使用は lease_used。
    assert_eq!(
        code(&fx, &pair_request("sess-1", "auth-1", &lease)),
        "lease_used"
    );
}

#[test]
fn pair_injection_selector_and_shape_mismatches_never_consume_the_lease() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let pair = fx.grant_full(
        "sess-1",
        "k1",
        60,
        Some("input[name=password]"),
        Some(USER_SELECTOR),
    );
    fx.live("sess-1");
    fx.open("sess-1", "auth-1", &pair);
    let before = fx.calls();
    // policy が username 欄を持つのに要求に無い。
    assert_eq!(
        code(&fx, &request("sess-1", "auth-1", &pair)),
        "selector_mismatch"
    );
    // username selector の byte 不一致。
    for other in [
        "#user",
        "input[name=j_username] ",
        "input[name=\"j_username\"]",
    ] {
        let mut req = pair_request("sess-1", "auth-1", &pair);
        req.username.as_mut().expect("username").selector = other.into();
        assert_eq!(code(&fx, &req), "selector_mismatch", "{other:?}");
    }
    // 型: username 欄が password / hidden。
    for ty in ["password", "hidden"] {
        let mut req = pair_request("sess-1", "auth-1", &pair);
        req.username.as_mut().expect("username").input_type = ty.into();
        assert_eq!(code(&fx, &req), "redisplay_field", "{ty}");
    }
    // 形: v1 に username・v2 に username 無し・username 欄が同じ要素・field が username・未知の版。
    let mut req = pair_request("sess-1", "auth-1", &pair);
    req.v = 1;
    assert_eq!(code(&fx, &req), "invalid_request");
    let mut req = request("sess-1", "auth-1", &pair);
    req.v = injection_ipc::PAIR_REQUEST_VERSION;
    assert_eq!(code(&fx, &req), "invalid_request");
    let mut req = pair_request("sess-1", "auth-1", &pair);
    req.username.as_mut().expect("username").object_id = req.object_id.clone();
    assert_eq!(code(&fx, &req), "invalid_request");
    let mut req = pair_request("sess-1", "auth-1", &pair);
    req.field = Field::Username;
    req.input_type = "text".into();
    assert_eq!(code(&fx, &req), "invalid_request");
    let mut req = pair_request("sess-1", "auth-1", &pair);
    req.v = 3;
    assert_eq!(code(&fx, &req), "unsupported_version");
    assert_eq!(
        fx.calls(),
        before,
        "no provider call before the lease is consumed"
    );
    // 1 欄 policy の lease に username 欄を付けた要求も lease 未消費で拒否。
    let single = fx.grant("sess-2", "k2", 60);
    fx.live("sess-2");
    fx.open("sess-2", "auth-2", &single);
    let before = fx.calls();
    assert_eq!(
        code(&fx, &pair_request("sess-2", "auth-2", &single)),
        "selector_mismatch"
    );
    assert_eq!(fx.calls(), before);
    // どの拒否の後も lease は使える。
    let (reply, _, _) = inject(&fx, &pair_request("sess-1", "auth-1", &pair));
    assert!(reply.ok, "{:?}", reply.code);
    let (reply, _, _) = inject(&fx, &request("sess-2", "auth-2", &single));
    assert!(reply.ok, "{:?}", reply.code);
}

// ---- 受付の並行（ADR 2026-11-11-credentiald-passed-stream-wait D4・D5）----

/// `ipc::serve_injection_streams`（本番と同じ受付）を別 thread で回す。登録と auth section は `registry` に
/// 直接書く（controller = この試験 process）。drop で黙った接続を閉じ、受付と全 thread の終わりを待つ。
struct Accepting {
    path: PathBuf,
    registry: Arc<LiveRegistry>,
    waiting: mpsc::Receiver<()>,
    silent: Vec<UnixStream>,
    stop: Arc<AtomicBool>,
    accept: Option<thread::JoinHandle<()>>,
}

impl Accepting {
    fn start(fx: &Fx) -> Self {
        Self::start_gated(fx, |_, _| {})
    }
    /// [`Accepting::start`] に、受付が接続を受付の枠の判定（`admit_stream`）へ渡す直前の出来事待ちを足したもの。
    /// `gate(i, stream)` は受付の thread で i 本目（0 起点）の接続について呼ばれ、戻るまでその接続は判定されない。
    fn start_gated(fx: &Fx, gate: impl Fn(usize, &UnixStream) + Send + 'static) -> Self {
        let path = fx.root.path().join("accept.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let registry = Arc::new(LiveRegistry::default());
        let service = InjectionService::new(
            Arc::clone(&fx.broker),
            Arc::clone(&registry),
            Admission::SameUidHarnessFacts(facts),
        );
        let (entered, waiting) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let until = Arc::clone(&stop);
        let accept = thread::spawn(move || {
            let streams = listener
                .incoming()
                .flatten()
                .take_while(move |_| !until.load(Ordering::SeqCst))
                .enumerate()
                .map(move |(i, stream)| {
                    gate(i, &stream);
                    stream
                });
            let on_wait = move || {
                let _ = entered.send(());
            };
            ipc::serve_injection_streams(streams, &service, &on_wait);
        });
        Self {
            path,
            registry,
            waiting,
            silent: Vec::new(),
            stop,
            accept: Some(accept),
        }
    }
    /// 稼働 session を登録して auth section を開く。controller = この試験 process、runtime = 子 process。
    fn live(&self, fx: &mut Fx, session_id: &str, section: &str, lease: &str) {
        let me = std::process::id();
        let (runtime_pid, runtime_start) = fx.child();
        self.registry
            .register(LiveSessionRegistration {
                session_id: session_id.into(),
                controller_pid: me,
                controller_start: process_start(me).expect("self start"),
                runtime_pid,
                runtime_start,
            })
            .expect("register");
        self.registry
            .open_section(AuthSectionRegistration {
                session_id: session_id.into(),
                auth_section_id: section.into(),
                lease_id: lease.into(),
                exact_origin: ORIGIN.into(),
                cdp_target_id: TARGET.into(),
            })
            .expect("open");
    }
    /// 要求を書かない接続を開き、その待ちの thread が待ちに入ったことを出来事で確かめる（保険 60 秒）。
    fn silent_stream(&mut self) {
        let stream = UnixStream::connect(&self.path).expect("connect");
        self.waiting
            .recv_timeout(Duration::from_secs(60))
            .expect("the silent stream's thread entered the wait");
        self.silent.push(stream);
    }
    /// 黙った接続のどれにも応答も close も来ていない（受付はまだ待っている）。
    fn assert_silent_streams_still_wait(&self) {
        for stream in &self.silent {
            let mut byte = 0u8;
            let n = unsafe {
                libc::recv(
                    stream.as_raw_fd(),
                    (&raw mut byte).cast(),
                    1,
                    libc::MSG_PEEK | libc::MSG_DONTWAIT,
                )
            };
            assert_eq!(n, -1, "a silent stream got a reply or was closed");
            assert_eq!(
                std::io::Error::last_os_error().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
    }
}

impl Drop for Accepting {
    fn drop(&mut self) {
        self.silent.clear();
        self.stop.store(true, Ordering::SeqCst);
        // accept を起こす接続。`take_while` が受付を終わらせ、scope が全 thread を待つ。
        let _ = UnixStream::connect(&self.path);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

/// 要求（長さ 4 byte + body）を sink FD 1 本付きで 1 回送り、送れた byte 数か送れなかった理由を返す。
fn offer(stream: &UnixStream, body: &[u8], sink: i32) -> std::io::Result<usize> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(body);
    let mut cmsg = [0u64; 4];
    let mut iov = libc::iovec {
        iov_base: out.as_mut_ptr().cast(),
        iov_len: out.len(),
    };
    let n = unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg.as_mut_ptr().cast();
        msg.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<i32>() as u32) as _;
        let c = libc::CMSG_FIRSTHDR(&msg);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<i32>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(c).cast::<i32>(), sink);
        libc::sendmsg(stream.as_raw_fd(), &msg, libc::MSG_NOSIGNAL)
    };
    if n < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

/// 長さつきの応答を 1 つ、長さの分だけ `read_exact` で読む。その後の EOF や `ECONNRESET`（受付が要求を読まずに
/// 閉じたとき）は読まない。
fn read_reply(stream: &mut UnixStream) -> InjectionReply {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).expect("reply length");
    let mut reply = vec![0u8; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut reply).expect("reply body");
    serde_json::from_slice(&reply).expect("reply")
}

/// 要求を sink FD 付きで送り、届いた応答の全体を返す。受付が枠の外の接続に拒否を書いて先に閉じていると、
/// 送信は `EPIPE` で失敗するが、拒否の応答は読めるので続ける（ADR 2026-11-11-credentiald-passed-stream-wait D5）。
fn offer_and_read_reply(socket: &Path, body: &[u8], sink: i32) -> InjectionReply {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(IO_TIMEOUT + Duration::from_secs(5)))
        .expect("timeout");
    let _ = offer(&stream, body, sink);
    read_reply(&mut stream)
}

/// D4: auth section を開いた peer の黙った接続が最初の要求を待っている間も、別の接続の要求は IO_TIMEOUT の
/// 内に照合され、lease はちょうど 1 回消費される。受付が 1 接続ずつだと、この要求は黙った接続の待ち
/// （最長 PASSED_STREAM_BACKSTOP の 120 秒）が終わるまで読まれない。
#[test]
fn concurrent_first_request_another_stream_is_answered_while_a_silent_stream_waits() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let mut acc = Accepting::start(&fx);
    let lease = fx.grant("sess-1", "k1", 60);
    acc.live(&mut fx, "sess-1", "auth-1", &lease);
    acc.silent_stream();
    let before = fx.calls();
    let begun = Instant::now();
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let (raw, frame) = inject_raw_at(&acc.path, &body, "ok", 1);
    let elapsed = begun.elapsed();
    let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
    assert!(reply.ok, "{:?}", reply.code);
    assert!(
        elapsed < IO_TIMEOUT,
        "the reply took {elapsed:?} (IO_TIMEOUT {IO_TIMEOUT:?})"
    );
    acc.assert_silent_streams_still_wait();
    assert_eq!(fx.calls(), before + 1);
    assert!(contains(&frame.expect("frame"), SENTINEL));
    assert!(!contains(&raw, SENTINEL));
    // 照合は直列のまま: 同じ lease の 2 回目は lease_used で、provider は呼ばれない。
    let (raw, frame) = inject_raw_at(&acc.path, &body, "ok", 1);
    let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
    assert_eq!(reply.code.as_deref(), Some("lease_used"));
    assert!(frame.is_none());
    assert_eq!(fx.calls(), before + 1);
    acc.assert_silent_streams_still_wait();
}

/// D5: 待つ接続が MAX_WAITING_STREAMS 本あるとき、次の接続は要求を読まれずにすぐ invalid_request になり、
/// lease も provider も使われない。待ちが終われば枠は戻り、同じ lease で注入できる。
#[test]
fn concurrent_first_request_streams_over_the_limit_are_denied_unread() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let mut acc = Accepting::start(&fx);
    let lease = fx.grant("sess-1", "k1", 60);
    acc.live(&mut fx, "sess-1", "auth-1", &lease);
    for _ in 0..ipc::MAX_WAITING_STREAMS {
        acc.silent_stream();
    }
    let before = fx.calls();
    let journal = fx.journal();
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let (broker_end, mux_end) = seqpacket();
    let sink = mux(mux_end, "ok");
    let begun = Instant::now();
    let reply = offer_and_read_reply(&acc.path, &body, broker_end.as_raw_fd());
    let elapsed = begun.elapsed();
    drop(broker_end);
    assert_eq!(reply.code.as_deref(), Some("invalid_request"));
    assert!(
        elapsed < IO_TIMEOUT,
        "the denial took {elapsed:?} (IO_TIMEOUT {IO_TIMEOUT:?})"
    );
    assert!(
        sink.join().expect("mux").is_none(),
        "nothing reached the sink"
    );
    assert_eq!(fx.calls(), before);
    assert_eq!(fx.journal(), journal, "the denied stream is not audited");
    acc.assert_silent_streams_still_wait();
    assert!(
        acc.waiting.try_recv().is_err(),
        "a stream over the limit never enters the wait"
    );

    // 黙った接続を閉じると待ちが終わって枠が戻る。戻るまでの間の拒否は lease に触れないので、
    // 注入が通るまで出来事として繰り返す（保険 60 秒）。戻る前の接続は受付が要求を読まずに拒否を書いて
    // 閉じるので、送信の失敗（EPIPE）と読み終えた後の ECONNRESET を無視して応答だけを読む。
    acc.silent.clear();
    let deadline = Instant::now() + Duration::from_secs(60);
    let (reply, frame) = loop {
        let (broker_end, mux_end) = seqpacket();
        let sink = mux(mux_end, "ok");
        let reply = offer_and_read_reply(&acc.path, &body, broker_end.as_raw_fd());
        drop(broker_end);
        let frame = sink.join().expect("mux");
        if reply.ok || Instant::now() >= deadline {
            break (reply, frame);
        }
        assert_eq!(reply.code.as_deref(), Some("invalid_request"));
        assert!(frame.is_none(), "a denied stream reaches no sink");
        assert_eq!(fx.calls(), before);
        thread::sleep(Duration::from_millis(10));
    };
    assert!(reply.ok, "{:?}", reply.code);
    assert!(contains(&frame.expect("frame"), SENTINEL));
    assert_eq!(fx.calls(), before + 1);
}

// ---- 上限超えの拒否と call_raw（task 01M9P4M5GATCYB3SXH3DCXYV03）----
// D5 の拒否は `admit_stream`（ipc.rs）が要求を読まずに `invalid_request` を書いて close する。client から見た
// 順は 2 つあり、受付の thread（試験の `Accepting::start_gated`）と client の socket の出来事待ちで決定的に作る:
// - 要求が先: 受付が接続に要求が届く（POLLIN）のを待ってから判定に渡す。daemon は未読の要求を受信 queue に
//   残して close するので、client の応答の後の read は ECONNRESET になる。
// - close が先: client が daemon の close（POLLHUP）を待ってから送る。client の sendmsg は EPIPE になる。

/// 受付の thread で、接続に要求が届く（POLLIN）まで待つ。要求は読まない。保険 60 秒で、切れたら待たずに進む。
fn wait_until_the_request_arrives(stream: &UnixStream) {
    let mut fd = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let _ = unsafe { libc::poll(&mut fd, 1, 60_000) };
}

/// client の socket で、daemon が接続を閉じる（POLLHUP）まで待つ（保険 60 秒）。送受信はしない。
fn wait_until_the_daemon_closes(stream: &UnixStream) {
    let mut fd = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut fd, 1, 60_000) };
    assert_eq!(rc, 1, "the daemon did not close the stream over the limit");
    assert_ne!(fd.revents & libc::POLLHUP, 0, "revents {:#x}", fd.revents);
}

/// D5: 枠が埋まっているとき、上限を超えた接続への拒否（要求は読まれない）は、controller の client
/// `injection_ipc::call_raw` に `invalid_request` の 1 応答として届く。要求が受付の判定より先に届いた順では、
/// daemon は未読の要求を残して close するので client の応答の後の read が ECONNRESET を返す。直す前の call_raw は
/// 応答を EOF まで読み、応答を受け取っていても `Error::Io` を返した（release gate の
/// `concurrent_first_request_streams_over_the_limit_are_denied_unread` の `call: Io`）。直した call_raw は長さ prefix の
/// 1 応答を読み、frame の後の ECONNRESET を終わりとする（ADR 2026-11-11-credentiald-passed-stream-wait の付記
/// 2026-12-12）。close が先の順は `src/injection_ipc.rs` の `over_limit_call_` が確かめる。既存の試験はこの順を作れない:
/// 前半は長さ prefix だけを読む生の client（`offer_and_read_reply`）で、後半の call_raw の loop は黙った接続の枠が
/// 戻った後に接続が判定される順でしか通らず、枠が戻る前に判定される順はスケジューラ任せで時々しか起きない。
#[test]
fn over_limit_call_denial_after_the_request_arrived_is_a_reply() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let mut acc = Accepting::start_gated(&fx, |i, stream| {
        if i >= ipc::MAX_WAITING_STREAMS {
            wait_until_the_request_arrives(stream);
        }
    });
    let lease = fx.grant("sess-1", "k1", 60);
    acc.live(&mut fx, "sess-1", "auth-1", &lease);
    for _ in 0..ipc::MAX_WAITING_STREAMS {
        acc.silent_stream();
    }
    let before = fx.calls();
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let (raw, frame) = inject_raw_at(&acc.path, &body, "ok", 1);
    let reply: InjectionReply = serde_json::from_slice(&raw).expect("reply");
    assert!(!reply.ok, "a stream over the limit must not be injected");
    assert_eq!(reply.code.as_deref(), Some("invalid_request"));
    assert!(frame.is_none(), "nothing reached the sink");
    assert_eq!(fx.calls(), before);
    acc.assert_silent_streams_still_wait();
    assert!(
        acc.waiting.try_recv().is_err(),
        "a stream over the limit never enters the wait"
    );
}

/// D5 の拒否の 2 つの順で、client の socket の syscall が返すもの（生の client で観測する）。要求が先なら
/// sendmsg は全 byte を送り、応答の後の read が ECONNRESET（daemon が要求を読まずに close した証拠）。close が先
/// なら sendmsg が EPIPE で、応答はそれでも読め、その後の read は EOF。直す前の call_raw は前者を read_to_end の Err、
/// 後者を sendmsg の失敗として、どちらも `Error::Io` にした。直した call_raw はどちらも応答を返す（付記 2026-12-12）。
/// 既存の試験は sendmsg の結果を捨て、応答の後を読まないので、どちらの順が起きたかも、要求が読まれずに残ったかも
/// 確かめられない。
#[test]
fn over_limit_call_raw_client_sees_econnreset_or_epipe_by_order() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let mut acc = Accepting::start_gated(&fx, |i, stream| {
        if i == ipc::MAX_WAITING_STREAMS {
            wait_until_the_request_arrives(stream);
        }
    });
    let lease = fx.grant("sess-1", "k1", 60);
    acc.live(&mut fx, "sess-1", "auth-1", &lease);
    for _ in 0..ipc::MAX_WAITING_STREAMS {
        acc.silent_stream();
    }
    let before = fx.calls();
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let (broker_end, mux_end) = seqpacket();
    let sink = mux(mux_end, "ok");
    let timeout = Some(IO_TIMEOUT + Duration::from_secs(5));

    // 要求が先の順（受付は要求が届くまで判定に渡さない）。
    let mut first = UnixStream::connect(&acc.path).expect("connect");
    first.set_read_timeout(timeout).expect("timeout");
    let sent = offer(&first, &body, broker_end.as_raw_fd()).map_err(|e| e.raw_os_error());
    assert_eq!(sent, Ok(4 + body.len()));
    assert_eq!(
        read_reply(&mut first).code.as_deref(),
        Some("invalid_request")
    );
    let after = first.read(&mut [0u8; 1]).map_err(|e| e.raw_os_error());
    assert_eq!(
        after,
        Err(Some(libc::ECONNRESET)),
        "the request was left unread"
    );

    // close が先の順（client は daemon の close を待ってから送る）。
    let mut second = UnixStream::connect(&acc.path).expect("connect");
    second.set_read_timeout(timeout).expect("timeout");
    wait_until_the_daemon_closes(&second);
    let sent = offer(&second, &body, broker_end.as_raw_fd()).map_err(|e| e.raw_os_error());
    assert_eq!(sent, Err(Some(libc::EPIPE)));
    assert_eq!(
        read_reply(&mut second).code.as_deref(),
        Some("invalid_request")
    );
    let after = second.read(&mut [0u8; 1]).map_err(|e| e.raw_os_error());
    assert_eq!(after, Ok(0));

    drop(broker_end);
    assert!(
        sink.join().expect("mux").is_none(),
        "nothing reached the sink"
    );
    assert_eq!(fx.calls(), before);
    acc.assert_silent_streams_still_wait();
}

/// D5: 枠の外の接続では、受付が拒否を書いて閉じた後に client が要求を送ると送信は失敗する（EPIPE）が、
/// 拒否の応答 invalid_request は読め、sink・provider・audit の journal は変わらない。拒否の書き込みと close を
/// 出来事（`recv(MSG_PEEK)` と `poll` の hang-up）で待ってから送るので、この順は毎回同じになる。
#[test]
fn concurrent_first_request_denial_is_read_when_the_send_fails() {
    let mut fx = Fx::new(Admission::SameUidHarnessFacts(facts));
    let mut acc = Accepting::start(&fx);
    let lease = fx.grant("sess-1", "k1", 60);
    acc.live(&mut fx, "sess-1", "auth-1", &lease);
    for _ in 0..ipc::MAX_WAITING_STREAMS {
        acc.silent_stream();
    }
    let before = fx.calls();
    let journal = fx.journal();
    let body = serde_json::to_vec(&request("sess-1", "auth-1", &lease)).expect("json");
    let mut stream = UnixStream::connect(&acc.path).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .expect("timeout");
    // 受付が拒否を書いたことを、要求を送る前に読み捨てずに待つ（保険 60 秒）。
    let mut byte = 0u8;
    let n = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            (&raw mut byte).cast(),
            1,
            libc::MSG_PEEK,
        )
    };
    assert_eq!(
        n,
        1,
        "the denial was written before the request: {}",
        std::io::Error::last_os_error()
    );
    // 受付が接続を閉じたことも待つ（保険 60 秒）。これで次の送信は必ず失敗する。
    let mut hangup = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLRDHUP,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut hangup, 1, 60_000) };
    assert_eq!(rc, 1, "{}", std::io::Error::last_os_error());
    assert_ne!(
        hangup.revents & libc::POLLHUP,
        0,
        "the denied stream was closed"
    );

    let (broker_end, mux_end) = seqpacket();
    let sink = mux(mux_end, "ok");
    let sent = offer(&stream, &body, broker_end.as_raw_fd());
    drop(broker_end);
    assert_eq!(
        sent.map_err(|e| e.kind()),
        Err(std::io::ErrorKind::BrokenPipe),
        "the request is sent after the close"
    );
    let reply = read_reply(&mut stream);
    assert!(!reply.ok);
    assert!(reply.receipt.is_none());
    assert_eq!(reply.code.as_deref(), Some("invalid_request"));
    assert!(
        sink.join().expect("mux").is_none(),
        "nothing reached the sink"
    );
    assert_eq!(fx.calls(), before);
    assert_eq!(fx.journal(), journal, "the denied stream is not audited");
    acc.assert_silent_streams_still_wait();
    assert!(
        acc.waiting.try_recv().is_err(),
        "a stream over the limit never enters the wait"
    );
}

/// Unix socket を置く試験用の一時 dir。socket の path は `sun_path`（108 byte）に収まる必要があり、
/// run の `TMPDIR` のような深い path の下では bind できないので、そのときは `/tmp` に作る。
fn short_tempdir() -> std::io::Result<tempfile::TempDir> {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 {
        std::path::PathBuf::from("/tmp")
    } else {
        base
    };
    tempfile::Builder::new().prefix("cz").tempdir_in(base)
}
