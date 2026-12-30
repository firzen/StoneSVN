use super::executor::{run, EXECUTABLE};
use super::state::{load, save};
use super::*;
use std::process::Command as SyncCommand;
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Fixture {
    dir: PathBuf,
    local: PathBuf,
    remote: PathBuf,
    peer: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn command(path: &Path, args: &[&str]) -> String {
    let executable = EXECUTABLE.get().unwrap().read().unwrap().clone();
    let result = SyncCommand::new(executable)
        .current_dir(path)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8_lossy(&result.stdout).trim().to_owned()
}
fn identity(path: &Path) {
    command(path, &["config", "core.autocrlf", "false"]);
    command(path, &["config", "user.name", "Integration Test"]);
    command(path, &["config", "user.email", "test@example.invalid"]);
}
async fn fixture() -> Fixture {
    configure(None)
        .await
        .expect("Git must be installed for integration tests");
    let dir = std::env::temp_dir().join(format!(
        "stonesvn-git-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let f = Fixture {
        local: dir.join("local"),
        remote: dir.join("remote.git"),
        peer: dir.join("peer"),
        dir,
    };
    command(
        &f.dir,
        &["init", "--bare", "--initial-branch=main", "remote.git"],
    );
    command(&f.dir, &["clone", "remote.git", "local"]);
    identity(&f.local);
    fs::write(f.local.join("a.txt"), "base\n").unwrap();
    fs::write(f.local.join("b.txt"), "base\n").unwrap();
    command(&f.local, &["add", "."]);
    command(&f.local, &["commit", "-m", "initial"]);
    command(&f.local, &["push", "-u", "origin", "main"]);
    command(&f.dir, &["clone", "remote.git", "peer"]);
    identity(&f.peer);
    f
}
fn peer_commit(f: &Fixture, name: &str, content: &str) {
    fs::write(f.peer.join(name), content).unwrap();
    command(&f.peer, &["add", "--", name]);
    command(&f.peer, &["commit", "-m", "remote change"]);
    command(&f.peer, &["push"]);
}
#[tokio::test]
async fn real_repositories_cover_submission_retry_and_recovery() {
    let f = fixture().await;
    // Selected content only; staged content and partially staged content remain private.
    fs::write(f.local.join("b.txt"), "staged elsewhere\n").unwrap();
    command(&f.local, &["add", "b.txt"]);
    fs::write(f.local.join("b.txt"), "working elsewhere\n").unwrap();
    fs::write(f.local.join("a.txt"), "selected\n").unwrap();
    let submitted = submit(&f.local, &["a.txt".into()], "selected commit")
        .await
        .unwrap();
    assert_eq!(
        command(&f.remote, &["rev-parse", "refs/heads/main"]),
        submitted
    );
    assert_eq!(command(&f.local, &["show", "HEAD:b.txt"]), "base");
    assert_eq!(command(&f.local, &["show", ":b.txt"]), "staged elsewhere");
    assert_eq!(
        fs::read_to_string(f.local.join("b.txt")).unwrap(),
        "working elsewhere\n"
    );
    // Rejected upload journals one commit and survives a reload/retry.
    let hook = f.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(f.local.join("a.txt"), "pending\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "pending commit")
        .await
        .is_err());
    let pending = load(&f.local).await.unwrap().pending.unwrap();
    let count = command(&f.local, &["rev-list", "--count", "HEAD"]);
    assert!(submit(&f.local, &[], "ignored on retry").await.is_err());
    assert_eq!(command(&f.local, &["rev-list", "--count", "HEAD"]), count);
    fs::remove_file(hook).unwrap();
    assert_eq!(
        submit(&f.local, &[], "ignored").await.unwrap(),
        pending.commit
    );
    assert!(load(&f.local).await.unwrap().pending.is_none());
    let logs = history(&f.local).await.unwrap();
    assert_eq!(logs.len(), 3);
    assert_eq!(logs[0].oid, pending.commit);
    assert!(commit_diff(&f.local, &pending.commit)
        .await
        .unwrap()
        .contains("+pending"));
    restore_revision(&f.local, &submitted, "a.txt")
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "selected\n"
    );

    // An external commit is never silently uploaded.
    command(&f.local, &["commit", "-m", "external staged commit"]);
    fs::write(f.local.join("a.txt"), "not uploaded\n").unwrap();
    let server = command(&f.remote, &["rev-parse", "refs/heads/main"]);
    assert!(submit(&f.local, &["a.txt".into()], "blocked")
        .await
        .unwrap_err()
        .contains("HEAD differs"));
    assert_eq!(
        command(&f.remote, &["rev-parse", "refs/heads/main"]),
        server
    );

    let f = fixture().await;
    let hook = f.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(f.local.join("a.txt"), "journal recovery\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "journal")
        .await
        .is_err());
    let mut state = load(&f.local).await.unwrap();
    let pending = state.pending.as_mut().unwrap();
    let expected = pending.commit.clone();
    command(
        &f.local,
        &[
            "update-ref",
            "refs/heads/main",
            &pending.base,
            &pending.commit,
        ],
    );
    pending.index_reconciled = false;
    save(&f.local, &state).await.unwrap();
    fs::remove_file(hook).unwrap();
    assert_eq!(
        submit(&f.local, &[], "never another commit").await.unwrap(),
        expected
    );
    assert_eq!(command(&f.remote, &["rev-list", "--count", "main"]), "2");

    let f = fixture().await;
    // Fetch + fast-forward protects and restores both index/worktree and untracked paths.
    fs::write(f.local.join("b.txt"), "staged\n").unwrap();
    command(&f.local, &["add", "b.txt"]);
    fs::write(f.local.join("b.txt"), "unstaged\n").unwrap();
    fs::write(f.local.join("未跟踪 @.txt"), "keep\n").unwrap();
    peer_commit(&f, "remote.txt", "remote\n");
    update(&f.local, "start").await.unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("未跟踪 @.txt")).unwrap(),
        "keep\n"
    );
    assert_eq!(command(&f.local, &["show", ":b.txt"]), "staged");
    assert_eq!(
        fs::read_to_string(f.local.join("b.txt")).unwrap(),
        "unstaged\n"
    );
    assert!(f.local.join("remote.txt").exists());
    assert!(load(&f.local).await.unwrap().update.is_none());

    let f = fixture().await;
    // Pending upload + concurrent remote commit creates a merge, preserving published history.
    let hook = f.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(f.local.join("a.txt"), "local conflict\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "local pending")
        .await
        .is_err());
    fs::remove_file(&hook).unwrap();
    peer_commit(&f, "a.txt", "remote conflict\n");
    assert!(update(&f.local, "start").await.is_err());
    let merge_details = conflict_details(&f.local, "a.txt").await.unwrap();
    assert_eq!(merge_details.local.as_deref(), Some("local conflict\n"));
    assert_eq!(merge_details.incoming.as_deref(), Some("remote conflict\n"));
    assert!(snapshot(&f.local)
        .await
        .unwrap()
        .files
        .iter()
        .any(|f| f.conflicted));
    update(&f.local, "abort").await.unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "local conflict\n"
    );
    assert!(update(&f.local, "start").await.is_err());
    fs::write(f.local.join("a.txt"), "resolved\n").unwrap();
    resolve(&f.local, &["a.txt".into()]).await.unwrap();
    update(&f.local, "continue").await.unwrap();
    let merged = submit(&f.local, &[], "retry").await.unwrap();
    assert_eq!(
        command(&f.remote, &["rev-parse", "refs/heads/main"]),
        merged
    );
    assert_eq!(
        command(&f.local, &["rev-list", "--parents", "-1", "HEAD"])
            .split_whitespace()
            .count(),
        3
    );
    let f = fixture().await;
    // Restoring dirty local changes can conflict even after a clean fast-forward.
    fs::write(f.local.join("a.txt"), "dirty local\n").unwrap();
    fs::write(f.local.join("keep.txt"), "untracked original\n").unwrap();
    peer_commit(&f, "a.txt", "remote changed\n");
    assert!(update(&f.local, "start").await.is_err());
    assert_eq!(
        load(&f.local).await.unwrap().update.as_ref().unwrap().phase,
        "restore-conflict"
    );
    assert!(snapshot(&f.local)
        .await
        .unwrap()
        .files
        .iter()
        .any(|f| f.conflicted));
    update(&f.local, "abort").await.unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "dirty local\n"
    );
    assert_eq!(
        fs::read_to_string(f.local.join("keep.txt")).unwrap(),
        "untracked original\n"
    );
    assert!(load(&f.local).await.unwrap().update.is_none());

    let f = fixture().await;
    // The conflict editor token rejects stale writes and shares the existing resolution model.
    fs::write(f.local.join("a.txt"), "dirty local\n").unwrap();
    peer_commit(&f, "a.txt", "remote changed\n");
    assert!(update(&f.local, "start").await.is_err());
    let details = conflict_details(&f.local, "a.txt").await.unwrap();
    assert_eq!(details.local.as_deref(), Some("dirty local\n"));
    assert_eq!(details.incoming.as_deref(), Some("remote changed\n"));
    let oriented = details.working.as_deref().unwrap();
    assert!(oriented.find("dirty local\n").unwrap() < oriented.find("=======").unwrap());
    assert!(oriented.find("remote changed\n").unwrap() > oriented.find("=======").unwrap());
    let raw = fs::read_to_string(f.local.join("a.txt")).unwrap();
    assert!(raw.find("remote changed\n").unwrap() < raw.find("=======").unwrap());
    fs::write(f.local.join("a.txt"), "edited elsewhere\n").unwrap();
    let resolution = crate::svn::ConflictResolution {
        token: details.token,
        text: Some("resolution\n".into()),
        properties: vec![],
        manual_text: true,
        manual_properties: false,
        tree: String::new(),
    };
    assert!(apply_conflict(&f.local, "a.txt", resolution)
        .await
        .unwrap_err()
        .contains("changed externally"));
    #[cfg(unix)]
    {
        let outside = f.local.parent().unwrap().join("conflict-link-target");
        fs::write(&outside, "outside unchanged\n").unwrap();
        fs::remove_file(f.local.join("a.txt")).unwrap();
        std::os::unix::fs::symlink(&outside, f.local.join("a.txt")).unwrap();
        assert!(conflict_details(&f.local, "a.txt").await.is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "outside unchanged\n");
        fs::remove_file(f.local.join("a.txt")).unwrap();
        fs::write(f.local.join("a.txt"), "edited elsewhere\n").unwrap();
    }
    resolve(&f.local, &["a.txt".into()]).await.unwrap();
    update(&f.local, "continue").await.unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "edited elsewhere\n"
    );

    let f = fixture().await;
    // Windows forbids '*' in file names; both variants still exercise literal brackets and @.
    let renamed = if cfg!(windows) {
        "中文 @ [literal].txt"
    } else {
        "中文 @ [*].txt"
    };
    command(&f.local, &["mv", "a.txt", renamed]);
    submit(&f.local, &[renamed.into()], "rename only")
        .await
        .unwrap();
    assert!(command(&f.local, &["ls-tree", "--name-only", "HEAD"]).contains("b.txt"));
    assert!(run(&f.local, &["show", "HEAD:a.txt"]).await.is_err());
    assert_eq!(
        run(&f.local, &["show", &format!("HEAD:{renamed}")])
            .await
            .unwrap(),
        "base"
    );

    let f = fixture().await;
    let initial = f.dir.join("new");
    create(&initial, None).await.unwrap();
    identity(&initial);
    let empty = f.dir.join("empty.git");
    command(&f.dir, &["init", "--bare", empty.to_str().unwrap()]);
    configure_remote(&initial, empty.to_str().unwrap(), "main")
        .await
        .unwrap();
    fs::write(initial.join("first.txt"), "first\n").unwrap();
    let oid = submit(&initial, &["first.txt".into()], "first commit")
        .await
        .unwrap();
    assert_eq!(command(&empty, &["rev-parse", "refs/heads/main"]), oid);
    let f = fixture().await;
    use serde_json::json;
    let shared = |command: &'static str, mut args: serde_json::Value| {
        args["path"] = json!(f.local.to_str().unwrap());
        super::shared::invoke(command, args)
    };
    let info = shared("svn_info", json!({})).await.unwrap();
    assert_eq!(info["revision"].as_str().unwrap().len(), 40);
    fs::write(f.local.join("新文件.txt"), "shared commit\n").unwrap();
    let status = shared("svn_status", json!({})).await.unwrap();
    assert!(status
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["path"] == "新文件.txt" && e["status_code"] == "unversioned"));
    let commit = shared(
        "svn_commit",
        json!({"files":["新文件.txt"],"message":"shared message"}),
    )
    .await
    .unwrap();
    assert_eq!(commit["success"], true);
    let page = shared("svn_log", json!({"limit":1})).await.unwrap();
    assert_eq!(page.as_array().unwrap().len(), 1);
    let current = page[0]["revision"].as_str().unwrap();
    assert_eq!(page[0]["changed_paths"][0]["path"], "新文件.txt");
    let older = shared("svn_log", json!({"limit":1,"startRev":current}))
        .await
        .unwrap();
    assert_eq!(older[0]["revision"], info["revision"]);
    let both = shared("svn_log", json!({"limit":20})).await.unwrap();
    assert_eq!(both.as_array().unwrap().len(), 2);
    assert_eq!(both[0], page[0]);
    assert_eq!(both[1], older[0]);
    assert_eq!(both[1]["changed_paths"].as_array().unwrap().len(), 2);
    let filtered = shared("svn_log", json!({"keyword":"INITIAL","limit":1}))
        .await
        .unwrap();
    assert_eq!(filtered, older);
    let messages = shared("svn_log", json!({"messagesOnly":true,"limit":20}))
        .await
        .unwrap();
    assert_eq!(messages[0]["message"], "shared message");
    assert_eq!(messages[1]["changed_paths"], json!([]));
    let paths = shared(
        "svn_comparison_paths",
        json!({"scope":".","oldRev":info["revision"],"newRev":current}),
    )
    .await
    .unwrap();
    assert_eq!(paths[0]["target"], "新文件.txt");
    assert_eq!(paths[0]["status"], "added");
    let preview = shared(
        "svn_file_preview",
        json!({"file":"新文件.txt","oldRev":current}),
    )
    .await
    .unwrap();
    assert!(preview["diff"].as_str().unwrap().contains("+shared commit"));
    let contents = shared(
        "svn_compare_contents",
        json!({"file":"新文件.txt","oldRev":current}),
    )
    .await
    .unwrap();
    assert_eq!(contents["original"], "");
    assert_eq!(contents["modified"], "shared commit\n");
    let properties = shared("svn_property_details", json!({"file":"新文件.txt"}))
        .await
        .unwrap();
    assert!(properties["info"]["revision"].is_string());
    assert_eq!(properties["properties"], json!([]));
    command(&f.peer, &["pull", "--ff-only"]);
    peer_commit(&f, "remote.txt", "shared remote\n");
    let incoming = shared("svn_incoming_state", json!({"limit":20}))
        .await
        .unwrap();
    assert_eq!(incoming["total"], 1);
    assert!(incoming["revision"].is_string());
    fs::write(f.local.join("a.txt"), "local protected\n").unwrap();
    fs::write(f.local.join("untracked.txt"), "untracked protected\n").unwrap();
    let updated = shared("svn_update", json!({"action":"start"}))
        .await
        .unwrap();
    assert_eq!(updated["files"][0]["path"], "remote.txt");
    assert!(updated["files"][0]["old_revision"].is_string());
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "local protected\n"
    );
    assert_eq!(
        fs::read_to_string(f.local.join("untracked.txt")).unwrap(),
        "untracked protected\n"
    );
    let impact = shared("svn_revert_preview", json!({"file":"."}))
        .await
        .unwrap();
    assert_eq!(impact.as_array().unwrap().len(), 1);
    shared("svn_revert", json!({"files":["."]})).await.unwrap();
    assert_eq!(fs::read_to_string(f.local.join("a.txt")).unwrap(), "base\n");
    // The existing application stash saves and reapplies Git patches through the shared API.
    fs::write(f.local.join("a.txt"), "stash through existing page\n").unwrap();
    let contents = shared("svn_compare_contents", json!({"file":"a.txt"}))
        .await
        .unwrap();
    assert_eq!(contents["original"], "base\n");
    assert_eq!(contents["modified"], "stash through existing page\n");
    let diff = shared("svn_diff", json!({"file":"a.txt"})).await.unwrap();
    let patch = diff["diff"].as_str().unwrap();
    shared("svn_apply_patch", json!({"patch":patch,"reverse":true}))
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(f.local.join("a.txt")).unwrap(), "base\n");
    shared("svn_apply_patch", json!({"patch":patch,"reverse":false}))
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "stash through existing page\n"
    );
    let traced = shared("svn_log", json!({"target":"新文件.txt","limit":20}))
        .await
        .unwrap();
    assert_eq!(traced.as_array().unwrap().len(), 1);
    assert_eq!(traced[0]["message"], "shared message");
    // Approved Properties settings update one local config, never the server or global config.
    let f = fixture().await;
    use super::settings::{self, SettingsEdit};
    let before = settings::read(&f.local).await.unwrap();
    let edited = settings::save(
        &f.local,
        SettingsEdit {
            token: before.token,
            remote_url: None,
            remote_branch: "main".into(),
            author_name: "Property Author".into(),
            author_email: "properties@example.invalid".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(edited.author_name, "Property Author");
    assert_eq!(
        command(&f.local, &["config", "--local", "user.name"]),
        "Property Author"
    );
    assert_eq!(
        command(&f.local, &["config", "--local", "branch.main.merge"]),
        "refs/heads/main"
    );
    assert_eq!(command(&f.remote, &["rev-list", "--count", "main"]), "1");
    let make_edit = |token: String| SettingsEdit {
        token,
        remote_url: None,
        remote_branch: "main".into(),
        author_name: "Another Author".into(),
        author_email: "another@example.invalid".into(),
    };
    command(&f.local, &["config", "stonesvn.external-edit", "true"]);
    let bytes = fs::read(f.local.join(".git/config")).unwrap();
    assert!(settings::save(&f.local, make_edit(edited.token))
        .await
        .unwrap_err()
        .contains("changed externally"));
    assert_eq!(fs::read(f.local.join(".git/config")).unwrap(), bytes);
    let current = settings::read(&f.local).await.unwrap();
    fs::write(f.local.join(".git/config.lock"), "other writer").unwrap();
    assert!(settings::save(&f.local, make_edit(current.token))
        .await
        .is_err());
    assert_eq!(
        fs::read_to_string(f.local.join(".git/config.lock")).unwrap(),
        "other writer"
    );
    fs::remove_file(f.local.join(".git/config.lock")).unwrap();
    let current = settings::read(&f.local).await.unwrap();
    let mut invalid = make_edit(current.token);
    invalid.remote_branch = "invalid branch".into();
    assert!(settings::save(&f.local, invalid).await.is_err());
    assert_eq!(fs::read(f.local.join(".git/config")).unwrap(), bytes);
    assert!(!f.local.join(".git/config.lock").exists());
    let secret = "https://hidden-user:secret@example.invalid/repo.git?token=hidden";
    command(&f.local, &["config", "remote.origin.url", secret]);
    let current = settings::read(&f.local).await.unwrap();
    assert!(!current.remote_url.contains("secret"));
    assert!(!current.remote_url.contains("hidden"));
    settings::save(&f.local, make_edit(current.token))
        .await
        .unwrap();
    assert_eq!(command(&f.local, &["config", "remote.origin.url"]), secret);
    // Branch operations are independent of Apply and refuse dirty worktrees.
    command(
        &f.local,
        &["config", "remote.origin.url", f.remote.to_str().unwrap()],
    );
    branch(&f.local, "feature/settings", true).await.unwrap();
    assert_eq!(
        settings::read(&f.local).await.unwrap().branch,
        "feature/settings"
    );
    fs::write(f.local.join("a.txt"), "dirty\n").unwrap();
    assert!(branch(&f.local, "main", false).await.is_err());
    revert(&f.local, &["a.txt".into()]).await.unwrap();
    branch(&f.local, "main", false).await.unwrap();
    let hook = f.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(f.local.join("a.txt"), "pending settings guard\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "pending")
        .await
        .is_err());
    let current = settings::read(&f.local).await.unwrap();
    assert!(current.blocked);
    let bytes = fs::read(f.local.join(".git/config")).unwrap();
    assert!(settings::save(&f.local, make_edit(current.token))
        .await
        .unwrap_err()
        .contains("pending upload"));
    assert!(branch(&f.local, "feature/settings", false).await.is_err());
    assert_eq!(fs::read(f.local.join(".git/config")).unwrap(), bytes);
    // New branches inherit a remote, publish only server-accepted history, and retry one commit.
    let f = fixture().await;
    let original = command(&f.local, &["rev-parse", "HEAD"]);
    branch(&f.local, "feature/first-publish", true)
        .await
        .unwrap();
    assert_eq!(
        command(&f.local, &["config", "branch.feature/first-publish.remote"]),
        "origin"
    );
    assert_eq!(
        command(&f.local, &["config", "branch.feature/first-publish.merge"]),
        "refs/heads/feature/first-publish"
    );
    peer_commit(&f, "remote-new.txt", "source branch advanced\n");
    let hook = f.remote.join("hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(f.local.join("a.txt"), "feature selected\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "first feature upload")
        .await
        .is_err());
    let pending = load(&f.local).await.unwrap().pending.unwrap();
    assert!(pending.base.is_empty());
    assert_eq!(pending.parent.as_deref(), Some(original.as_str()));
    let count = command(&f.local, &["rev-list", "--count", "HEAD"]);
    fs::remove_file(hook).unwrap();
    assert_eq!(
        submit(&f.local, &[], "retry without another commit")
            .await
            .unwrap(),
        pending.commit
    );
    assert_eq!(command(&f.local, &["rev-list", "--count", "HEAD"]), count);
    assert_eq!(
        command(
            &f.remote,
            &["rev-parse", "refs/heads/feature/first-publish"]
        ),
        pending.commit
    );
    branch(&f.local, "main", false).await.unwrap();
    branch(&f.local, "feature/external-unpublished", true)
        .await
        .unwrap();
    fs::write(f.local.join("external.txt"), "external unpublished\n").unwrap();
    command(&f.local, &["add", "external.txt"]);
    command(&f.local, &["commit", "-m", "external local commit"]);
    let before = command(&f.local, &["rev-parse", "HEAD"]);
    fs::write(f.local.join("a.txt"), "must not carry external commit\n").unwrap();
    assert!(submit(&f.local, &["a.txt".into()], "blocked new branch")
        .await
        .unwrap_err()
        .contains("HEAD differs"));
    assert_eq!(command(&f.local, &["rev-parse", "HEAD"]), before);
    assert!(run(
        &f.remote,
        &[
            "rev-parse",
            "--verify",
            "refs/heads/feature/external-unpublished"
        ]
    )
    .await
    .is_err());
    // Exercise the real native stash handlers, including Git status validation and binary data.
    let f = fixture().await;
    let root = f.local.to_string_lossy().to_string();
    fs::create_dir_all(f.local.join("新目录/empty")).unwrap();
    fs::write(f.local.join("新目录/data.bin"), [0, 255, 13, 10]).unwrap();
    let entries = crate::read_unversioned_files(
        root.clone(),
        vec!["新目录".into(), "新目录/data.bin".into(), "新目录".into()],
    )
    .await
    .unwrap();
    assert_eq!(entries.len(), 3);
    assert!(
        crate::read_unversioned_files(root.clone(), vec!["a.txt".into()])
            .await
            .is_err()
    );
    assert!(crate::delete_unversioned(root.clone(), vec![".git".into()])
        .await
        .is_err());
    assert!(f.local.join(".git/config").exists());
    crate::delete_unversioned(
        root.clone(),
        vec!["新目录".into(), "新目录/data.bin".into()],
    )
    .await
    .unwrap();
    crate::restore_unversioned_files(root.clone(), entries.clone(), true)
        .await
        .unwrap();
    assert!(!f.local.join("新目录").exists());
    crate::restore_unversioned_files(root.clone(), entries, false)
        .await
        .unwrap();
    assert_eq!(
        fs::read(f.local.join("新目录/data.bin")).unwrap(),
        [0, 255, 13, 10]
    );
    assert!(f.local.join("新目录/empty").is_dir());
    fs::create_dir_all(f.local.join("mixed")).unwrap();
    fs::write(f.local.join("mixed/tracked"), "tracked\n").unwrap();
    command(&f.local, &["add", "mixed/tracked"]);
    fs::write(f.local.join("mixed/new"), "untracked\n").unwrap();
    assert!(
        crate::read_unversioned_files(root.clone(), vec!["mixed".into()])
            .await
            .is_err()
    );
    assert!(
        crate::delete_unversioned(root.clone(), vec!["mixed".into()])
            .await
            .is_err()
    );
    assert!(f.local.join("mixed/tracked").exists());
    assert!(f.local.join("mixed/new").exists());
    fs::create_dir_all(f.local.join("nested/.git")).unwrap();
    assert!(
        crate::read_unversioned_files(root.clone(), vec!["nested".into()])
            .await
            .is_err()
    );
    assert!(
        crate::delete_unversioned(root.clone(), vec!["nested".into()])
            .await
            .is_err()
    );
    let stored = crate::StashUnversionedEntry {
        path: "restore.bin".into(),
        kind: "file".into(),
        content_base64: Some("AA==".into()),
    };
    let invalid = crate::StashUnversionedEntry {
        path: "invalid.bin".into(),
        kind: "file".into(),
        content_base64: Some("!invalid!".into()),
    };
    assert!(
        crate::restore_unversioned_files(root.clone(), vec![stored.clone(), invalid], true)
            .await
            .is_err()
    );
    assert!(!f.local.join("restore.bin").exists());
    assert!(crate::restore_unversioned_files(
        root.clone(),
        vec![stored.clone(), stored.clone()],
        false
    )
    .await
    .is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(f.local.join("missing-target"), f.local.join("restore.bin"))
            .unwrap();
        assert!(
            crate::restore_unversioned_files(root.clone(), vec![stored], false)
                .await
                .is_err()
        );
        assert!(!f.local.join("missing-target").exists());
    }
    // A restore conflict must preserve unrelated staged/unstaged boundaries, including abort.
    for (abort, staged_conflict) in [(false, false), (true, false), (false, true), (true, true)] {
        let f = fixture().await;
        fs::write(f.peer.join("c.txt"), "base\n").unwrap();
        fs::write(f.peer.join("d.txt"), "base\n").unwrap();
        command(&f.peer, &["add", "c.txt", "d.txt"]);
        command(&f.peer, &["commit", "-m", "more tracked files"]);
        command(&f.peer, &["push"]);
        update(&f.local, "start").await.unwrap();
        if staged_conflict {
            fs::write(f.local.join("a.txt"), "staged conflict\n").unwrap();
            command(&f.local, &["add", "a.txt"]);
        }
        fs::write(f.local.join("a.txt"), "local conflict\n").unwrap();
        fs::write(f.local.join("b.txt"), "staged b\n").unwrap();
        command(&f.local, &["add", "b.txt"]);
        fs::write(f.local.join("b.txt"), "working b\n").unwrap();
        fs::write(f.local.join("c.txt"), "unstaged c\n").unwrap();
        fs::write(f.local.join("d.txt"), "staged d\n").unwrap();
        command(&f.local, &["add", "d.txt"]);
        peer_commit(&f, "a.txt", "remote conflict\n");
        assert!(update(&f.local, "start").await.is_err());
        assert_eq!(
            load(&f.local).await.unwrap().update.as_ref().unwrap().phase,
            "restore-conflict"
        );
        for (file, expected) in [
            ("b.txt", "staged b"),
            ("c.txt", "base"),
            ("d.txt", "staged d"),
        ] {
            assert_eq!(command(&f.local, &["show", &format!(":{file}")]), expected);
        }
        assert_eq!(
            fs::read_to_string(f.local.join("b.txt")).unwrap(),
            "working b\n"
        );
        assert_eq!(
            fs::read_to_string(f.local.join("c.txt")).unwrap(),
            "unstaged c\n"
        );
        if abort {
            update(&f.local, "abort").await.unwrap();
        } else {
            fs::write(f.local.join("a.txt"), "reviewed result\n").unwrap();
            resolve(&f.local, &["a.txt".into()]).await.unwrap();
            update(&f.local, "continue").await.unwrap();
        }
        for (file, expected) in [
            ("b.txt", "staged b"),
            ("c.txt", "base"),
            ("d.txt", "staged d"),
        ] {
            assert_eq!(command(&f.local, &["show", &format!(":{file}")]), expected);
        }
        assert_eq!(
            fs::read_to_string(f.local.join("b.txt")).unwrap(),
            "working b\n"
        );
        assert_eq!(
            fs::read_to_string(f.local.join("c.txt")).unwrap(),
            "unstaged c\n"
        );
        assert_eq!(
            command(&f.local, &["show", ":a.txt"]),
            if staged_conflict {
                "staged conflict"
            } else if abort {
                "base"
            } else {
                "remote conflict"
            }
        );
        assert!(load(&f.local).await.unwrap().update.is_none());
    }
    // Shared-page stashes hide selected staged edits and restore the index/worktree split.
    let f = fixture().await;
    fs::write(f.local.join("a.txt"), "STAGED CONTENT\n").unwrap();
    command(&f.local, &["add", "a.txt"]);
    fs::write(f.local.join("a.txt"), "WORKTREE CONTENT\n").unwrap();
    fs::write(f.local.join("b.txt"), "OTHER STAGED\n").unwrap();
    command(&f.local, &["add", "b.txt"]);
    let staged_before = command(&f.local, &["show", ":a.txt"]);
    let patch = super::operations::diff(&f.local, "a.txt").await.unwrap();
    let delta = super::stash::prepare(
        &f.local,
        vec![super::stash::Selection {
            path: "a.txt".into(),
            ranges: vec![(1, 1)],
        }],
    )
    .await
    .unwrap();
    assert!(!delta.patch.is_empty());
    let stored = serde_json::to_value(&delta).unwrap();
    super::stash::apply(&f.local, &patch, delta, true)
        .await
        .unwrap();
    assert_eq!(command(&f.local, &["show", ":a.txt"]), "base");
    assert_eq!(fs::read_to_string(f.local.join("a.txt")).unwrap(), "base\n");
    assert_eq!(command(&f.local, &["show", ":b.txt"]), "OTHER STAGED");
    super::stash::apply(
        &f.local,
        &patch,
        serde_json::from_value(stored.clone()).unwrap(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(command(&f.local, &["show", ":a.txt"]), staged_before);
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "WORKTREE CONTENT\n"
    );
    assert_eq!(command(&f.local, &["show", ":b.txt"]), "OTHER STAGED");
    // An apply conflict must change neither the index nor the working file.
    fs::write(f.local.join("a.txt"), "CONCURRENT WORKTREE\n").unwrap();
    let index_before = fs::read(f.local.join(".git/index")).unwrap();
    assert!(super::stash::apply(
        &f.local,
        &patch,
        serde_json::from_value(stored).unwrap(),
        false
    )
    .await
    .is_err());
    assert_eq!(fs::read(f.local.join(".git/index")).unwrap(), index_before);
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "CONCURRENT WORKTREE\n"
    );
    // Recover process interruption after only the worktree half of apply landed.
    let f = fixture().await;
    fs::write(f.local.join("a.txt"), "stage\n").unwrap();
    command(&f.local, &["add", "a.txt"]);
    fs::write(f.local.join("a.txt"), "working\n").unwrap();
    let patch = super::operations::diff(&f.local, "a.txt").await.unwrap();
    let delta = super::stash::prepare(
        &f.local,
        vec![super::stash::Selection {
            path: "a.txt".into(),
            ranges: vec![(1, 1)],
        }],
    )
    .await
    .unwrap();
    let stored = serde_json::to_value(&delta).unwrap();
    super::stash::apply(&f.local, &patch, delta, true)
        .await
        .unwrap();
    fs::write(f.local.join("a.txt"), "working\n").unwrap();
    fs::write(
        f.local.join(".git/index.lock"),
        b"StoneSVN stash index lock v1\n",
    )
    .unwrap();
    super::stash::apply(
        &f.local,
        &patch,
        serde_json::from_value(stored).unwrap(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(command(&f.local, &["show", ":a.txt"]), "stage");
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "working\n"
    );
    assert!(!f.local.join(".git/index.lock").exists());
    // Recover a hide interrupted after worktree reversal, leaving its original index.
    let delta = super::stash::prepare(
        &f.local,
        vec![super::stash::Selection {
            path: "a.txt".into(),
            ranges: vec![(1, 1)],
        }],
    )
    .await
    .unwrap();
    let stored = serde_json::to_value(&delta).unwrap();
    fs::write(f.local.join("a.txt"), "base\n").unwrap();
    super::stash::apply(
        &f.local,
        &patch,
        serde_json::from_value(stored.clone()).unwrap(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(command(&f.local, &["show", ":a.txt"]), "stage");
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "working\n"
    );
    // An external Git lock must never be treated as StoneSVN recovery state.
    fs::write(f.local.join(".git/index.lock"), b"external tool").unwrap();
    assert!(super::stash::apply(
        &f.local,
        &patch,
        serde_json::from_value(stored).unwrap(),
        false
    )
    .await
    .is_err());
    assert_eq!(
        fs::read(f.local.join(".git/index.lock")).unwrap(),
        b"external tool"
    );
    // Partial-hunk stashes leave another hunk's staged and working bytes intact.
    let f = fixture().await;
    let baseline = (1..=24).map(|i| format!("line {i}\n")).collect::<String>();
    fs::write(f.local.join("a.txt"), &baseline).unwrap();
    command(&f.local, &["add", "a.txt"]);
    command(&f.local, &["commit", "-m", "multiline baseline"]);
    let staged = baseline
        .replace("line 1\n", "staged first\n")
        .replace("line 24\n", "staged last\n");
    fs::write(f.local.join("a.txt"), &staged).unwrap();
    command(&f.local, &["add", "a.txt"]);
    let working = staged.replace("staged first\n", "working first\n");
    fs::write(f.local.join("a.txt"), &working).unwrap();
    let full_patch = super::operations::diff(&f.local, "a.txt").await.unwrap();
    let second = full_patch.match_indices("\n@@ ").nth(1).unwrap().0 + 1;
    let patch = &full_patch[..second];
    let delta = super::stash::prepare(
        &f.local,
        vec![super::stash::Selection {
            path: "a.txt".into(),
            ranges: vec![(1, 1)],
        }],
    )
    .await
    .unwrap();
    let saved = serde_json::to_value(&delta).unwrap();
    super::stash::apply(&f.local, patch, delta, true)
        .await
        .unwrap();
    assert_eq!(
        command(&f.local, &["show", ":a.txt"]),
        baseline.replace("line 24\n", "staged last\n").trim_end()
    );
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        baseline.replace("line 24\n", "staged last\n")
    );
    super::stash::apply(
        &f.local,
        patch,
        serde_json::from_value(saved).unwrap(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(command(&f.local, &["show", ":a.txt"]), staged.trim_end());
    assert_eq!(fs::read_to_string(f.local.join("a.txt")).unwrap(), working);
    // Cancellation between the protection journal and merge must not require a nonexistent stash.
    let f = fixture().await;
    let head = command(&f.local, &["rev-parse", "HEAD"]);
    let recovery = super::state::Update {
        branch: "main".into(),
        marker: "cancelled-clean-protection".into(),
        backup: None,
        merged: None,
        base: head.clone(),
        incoming: head,
        stash: None,
        protected_changes: Some(false),
        phase: "protect".into(),
    };
    save(
        &f.local,
        &super::state::State {
            pending: None,
            update: Some(recovery.clone()),
        },
    )
    .await
    .unwrap();
    update(&f.local, "continue").await.unwrap();
    assert!(load(&f.local).await.unwrap().update.is_none());
    save(
        &f.local,
        &super::state::State {
            pending: None,
            update: Some(recovery.clone()),
        },
    )
    .await
    .unwrap();
    update(&f.local, "abort").await.unwrap();
    assert!(load(&f.local).await.unwrap().update.is_none());
    let mut dirty_recovery = recovery;
    dirty_recovery.protected_changes = Some(true);
    fs::write(f.local.join("a.txt"), "stash creation never started\n").unwrap();
    save(
        &f.local,
        &super::state::State {
            pending: None,
            update: Some(dirty_recovery),
        },
    )
    .await
    .unwrap();
    update(&f.local, "abort").await.unwrap();
    assert_eq!(
        fs::read_to_string(f.local.join("a.txt")).unwrap(),
        "stash creation never started\n"
    );
    assert!(load(&f.local).await.unwrap().update.is_none());
}

#[tokio::test]
#[ignore = "downloads are tested explicitly with STONESVN_GIT_RUNTIME_ARCHIVE"]
async fn pinned_runtime_offline_install_is_verified_and_atomic() {
    let archive = PathBuf::from(
        std::env::var_os("STONESVN_GIT_RUNTIME_ARCHIVE").expect("Set runtime archive path"),
    );
    let directory =
        std::env::temp_dir().join(format!("stonesvn-runtime-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    let installed = runtime::install(&directory, Some(&archive)).await.unwrap();
    assert!(Path::new(&installed).starts_with(&directory));
    let pointer = fs::read(directory.join("active")).unwrap();
    let invalid = directory.join("invalid.tar.gz");
    fs::write(&invalid, b"corrupt").unwrap();
    assert!(runtime::install(&directory, Some(&invalid))
        .await
        .unwrap_err()
        .contains("SHA256"));
    assert_eq!(fs::read(directory.join("active")).unwrap(), pointer);
    let repository = directory.join("repository");
    create(&repository, None).await.unwrap();
    identity(&repository);
    fs::write(repository.join("test.txt"), "runtime is real\n").unwrap();
    assert_eq!(snapshot(&repository).await.unwrap().files.len(), 1);
    assert!(diff(&repository, "test.txt")
        .await
        .unwrap()
        .contains("+runtime is real"));
    if std::env::var_os("STONESVN_GIT_RUNTIME_NETWORK").is_some() {
        let received = run(
            &repository,
            &[
                "ls-remote",
                "https://github.com/firzen/StoneSVN.git",
                "HEAD",
            ],
        )
        .await
        .unwrap();
        assert_eq!(received.split_whitespace().next().unwrap().len(), 40);
    }
    fs::remove_dir_all(directory).unwrap();
}
