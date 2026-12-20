//! Live check of session listing and killing: `cargo run --example sessions_probe -- <alias>`.
//! Creates and removes a throwaway session `paneline-sesstest`; touches nothing else.
use paneline_lib::tmux::sessions;
use paneline_lib::types::ConnTarget;

#[tokio::main]
async fn main() {
    let alias = std::env::args().nth(1).unwrap_or_else(|| "c8gn".into());
    let t = ConnTarget::Alias {
        alias: alias.clone(),
    };
    let name = "paneline-sesstest";
    let show = |v: &Vec<paneline_lib::types::SessionInfo>| {
        v.iter()
            .map(|s| format!("{}(w{} a{})", s.name, s.windows, s.attached))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let before = sessions::list(&t).await.expect("list");
    println!("before: [{}]", show(&before));
    let ok = std::process::Command::new("ssh")
        .args([
            "-o",
            "BatchMode=yes",
            &alias,
            "--",
            "tmux",
            "-u",
            "new-session",
            "-d",
            "-s",
            name,
        ])
        .status()
        .unwrap()
        .success();
    assert!(ok, "create test session");
    let mid = sessions::list(&t).await.expect("list");
    println!("with test session: [{}]", show(&mid));
    assert!(mid.iter().any(|s| s.name == name), "test session listed");
    sessions::kill(&t, name).await.expect("kill");
    let after = sessions::list(&t).await.expect("list");
    println!("after kill: [{}]", show(&after));
    assert!(!after.iter().any(|s| s.name == name), "test session gone");
    assert!(sessions::kill(&t, "bad name;x").await.is_err());
    println!("SESSIONS PROBE PASSED ({alias})");
}
