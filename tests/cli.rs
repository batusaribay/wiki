use std::process::{Command, Output, Stdio};

fn wiki(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wiki"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to run wiki")
}

#[test]
fn no_arguments_prints_plain_help() {
    let out = wiki(&[]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Usage: wiki [OPTIONS] <QUERY>"));
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn boolean_flags_reject_values() {
    let out = wiki(&["--json=unexpected", "rust"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--json does not take a value"));
}

#[test]
fn option_terminator_allows_hyphenated_queries() {
    let out = wiki(&["--lang", "../evil", "--", "--help"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid Wikipedia language code"));
}

#[test]
fn rejects_unknown_sources_before_fetching() {
    let out = wiki(&["--source", "example", "rust"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown source"));
}

#[cfg(unix)]
#[test]
fn rejects_non_utf8_arguments_without_panicking() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let out = Command::new(env!("CARGO_BIN_EXE_wiki"))
        .arg(OsString::from_vec(vec![b'r', 0x80]))
        .stdin(Stdio::null())
        .output()
        .expect("failed to run wiki");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("valid UTF-8"));
}

#[test]
fn pager_requires_a_terminal() {
    let out = wiki(&["--pager", "rust"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a terminal"));
}

#[test]
fn rejects_mode_conflicts() {
    for args in [
        vec!["--discover", "rust"],
        vec!["--search", "--full", "rust"],
        vec!["--limit", "3", "rust"],
        vec!["--sections", "--section", "history", "rust"],
        vec!["--discover", "--search"],
        vec!["--section", "", "rust"],
        vec!["--speak", "--pager", "rust"],
        vec!["--speak", "--slow", "rust"],
        vec!["--speak", "--json", "rust"],
        vec!["--speak", "--search", "rust"],
        vec!["--speak", "--sections", "rust"],
    ] {
        let out = wiki(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn speak_only_accepts_english() {
    let out = wiki(&["--speak", "--lang", "tr", "kedi"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("only speaks English"));
}

#[test]
fn rejects_reader_flags_on_other_sources() {
    let out = wiki(&["--source", "itsfoss", "--full", "linux"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("only apply to Wikipedia"));

    let out = wiki(&["--source", "wikihow", "--lang", "tr", "water"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--lang only applies to Wikipedia"));

    let out = wiki(&["--discover", "--source", "itsfoss"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn config_errors_are_runtime_failures() {
    let dir = std::env::temp_dir().join(format!(
        "wiki-config-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.subsec_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(dir.join("wiki")).unwrap();
    std::fs::write(dir.join("wiki/config.toml"), "source = \"example\"").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_wiki"))
        .arg("rust")
        .env("XDG_CONFIG_HOME", &dir)
        .stdin(Stdio::null())
        .output()
        .expect("failed to run wiki");

    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown source"));
    std::fs::remove_dir_all(dir).unwrap();
}
