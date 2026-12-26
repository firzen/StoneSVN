//! Repository-side copies and working-copy switches are separate mutations.
use super::{
    executor::{execute_svn, SvnError},
    merge,
    operations::{info, url_for_path},
    update_result::{switch_with_result, UpdateResult},
};

async fn destination(path: &str, source: &str, target: &str) -> Result<String, SvnError> {
    merge::validate_source(target)?;
    let current = info(path).await?;
    if current.url != source || current.node_kind != "dir" {
        return Err(SvnError::InvalidArguments("BRANCH_CHANGED".into()));
    }
    let url = url_for_path(&current.repository_root, &target[2..])?;
    if url == source {
        return Err(SvnError::InvalidArguments("BRANCH_SAME".into()));
    }
    Ok(url)
}

pub async fn create_branch(
    path: &str,
    source: &str,
    target: &str,
    revision: Option<u64>,
    message: &str,
) -> Result<String, SvnError> {
    if message.trim().is_empty() || revision == Some(0) {
        return Err(SvnError::InvalidArguments("BRANCH_INPUT".into()));
    }
    let url = destination(path, source, target).await?;
    // SVN otherwise treats an existing destination as a parent folder.
    match execute_svn(&["info", "--xml", "--", &format!("{url}@HEAD")], Some(path)).await {
        Ok(_) => return Err(SvnError::InvalidArguments("BRANCH_EXISTS".into())),
        Err(e)
            if ["W170000", "W160013", "E160013"]
                .iter()
                .any(|code| e.to_string().contains(code)) => {}
        Err(e) => return Err(e),
    }
    let rev = revision.map_or_else(|| "HEAD".to_owned(), |r| r.to_string());
    execute_svn(
        &[
            "copy",
            "--parents",
            "-r",
            &rev,
            "-m",
            message,
            "--",
            &format!("{source}@{rev}"),
            &format!("{url}@"),
        ],
        Some(path),
    )
    .await
}

pub async fn switch_branch(
    path: &str,
    source: &str,
    target: &str,
) -> Result<UpdateResult, SvnError> {
    let url = destination(path, source, target).await?;
    merge::check_working_copy(path).await?;
    switch_with_result(path, &url).await
}
