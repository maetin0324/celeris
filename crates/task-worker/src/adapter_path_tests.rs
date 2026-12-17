//! run の `PATH` の先頭に置く dir（`AdapterSettings::path_first`）と、その組み立て `path_with_first` の試験
//! （ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D1）。

use super::*;
use AdapterSetting as S;

fn kv(k: &str, v: &str) -> (String, String) {
    (k.to_string(), v.to_string())
}

/// ADR 2026-12-07-goal-loop-real-llm-loop 付記 pivot-fix8 D1: `path_first` は env を重ねた後の実効の `PATH`
/// （adapter の env の最後の `PATH`）の前に置き、adapter の道具の dir を落とさない。`PATH` が無ければ process の
/// `PATH` の前に置く。`path_first` だけでも [`AdapterSetting::Env`] の指定になる（受けない adapter は `unsupported`
/// に出す）。run の設定の `PATH` を process の `PATH` から組んで末尾に重ねると adapter の `PATH` を上書きし、
/// `celeris` の `cap_probe_real_daemon` が実 daemon でだけ検出した。この試験は同じ不変条件を adapter の設定の単位で見る。
#[test]
fn adapter_settings_path_first_goes_before_the_effective_path() {
    let settings = AdapterSettings {
        env: vec![kv("PATH", "/adapter/tools:/usr/bin:/rel/bin")],
        path_first: Some(PathBuf::from("/rel/bin")),
        ..AdapterSettings::default()
    };
    assert_eq!(settings.requested(), [S::Env]);
    let mut env = vec![kv("PATH", "/harness/bin:/usr/bin"), kv("B", "x")];
    settings.apply_env(&mut env);
    assert_eq!(
        env.last(),
        Some(&kv("PATH", "/rel/bin:/adapter/tools:/usr/bin"))
    );

    let only_dir = AdapterSettings {
        path_first: Some(PathBuf::from("/rel/bin")),
        ..AdapterSettings::default()
    };
    assert_eq!(only_dir.requested(), [S::Env]);
    let mut env = vec![kv("PATH", "/harness/bin:/usr/bin")];
    only_dir.apply_env(&mut env);
    assert_eq!(
        env.last(),
        Some(&kv("PATH", "/rel/bin:/harness/bin:/usr/bin"))
    );

    let mut env = Vec::new();
    only_dir.apply_env(&mut env);
    let expected = path_with_first(Path::new("/rel/bin"), std::env::var_os("PATH"));
    assert_eq!(env, [("PATH".to_owned(), expected.expect("utf-8 PATH"))]);
}

/// `path_with_first`: dir を先頭に 1 回だけ置き、継いだ `PATH` の同じ dir を落とす。継いだ `PATH` が無ければ dir だけ。
#[test]
fn path_with_first_puts_the_dir_first_once() {
    assert_eq!(
        path_with_first(
            Path::new("/rel/bin"),
            Some("/rel/bin:/usr/bin:/rel/bin".into())
        )
        .as_deref(),
        Some("/rel/bin:/usr/bin")
    );
    assert_eq!(
        path_with_first(Path::new("/rel/bin"), None).as_deref(),
        Some("/rel/bin")
    );
}
