use super::executor::{execute_svn, SvnError};
use super::operations::{
    diff_with_text_override, normalize_workspace_diff_file, resolve_workspace_file_path,
};
use super::update_result::local_pair;
use crate::DiffResult;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct FilePreviewResult {
    #[serde(flatten)]
    pub result: DiffResult,
    pub preview_kind: &'static str,
    pub image_data: Option<String>,
    pub can_open: bool,
}

#[derive(Debug, Serialize)]
pub struct CompareContents {
    pub original: String,
    pub modified: String,
}

// Repository URLs from history already carry a peg revision. Keep that peg
// (including when reading an older operative revision across a rename).
pub(super) fn comparison_target(file: &str, peg: &str) -> String {
    if file.contains("://") {
        if let Some((path, revision)) = file.rsplit_once('@') {
            if path
                .rfind('/')
                .is_some_and(|slash| slash > path.find("://").unwrap() + 2)
                && !revision.is_empty()
                && (revision.bytes().all(|byte| byte.is_ascii_digit())
                    || matches!(revision, "HEAD" | "BASE" | "COMMITTED" | "PREV"))
            {
                return file.to_string();
            }
        }
    }
    format!("{file}@{peg}")
}

// Only missing-node errors represent an empty side. Authentication and I/O
// failures must remain visible rather than being presented as file deletions.
async fn revision_bytes(
    workspace: &str,
    file: &str,
    revision: &str,
    peg: &str,
) -> Result<Vec<u8>, SvnError> {
    let target = comparison_target(file, peg);
    match super::executor::cat_bytes(&["cat", "-r", revision, "--", &target], workspace).await {
        Ok(text) => Ok(text),
        Err(error)
            if [
                "E160013", "W160013", "E155010", "W200017", "W200005", "E195012",
            ]
            .iter()
            .any(|code| error.to_string().contains(code)) =>
        {
            Ok(Vec::new())
        }
        Err(error) if revision == "BASE" && error.to_string().contains("E200009") => {
            let xml = super::executor::execute_svn(
                &["status", "--xml", "--depth", "empty", "--", &target],
                Some(workspace),
            )
            .await?;
            let entries = super::parser::parse_status_xml(&xml)?;
            if entries
                .iter()
                .any(|entry| entry.status_code == "added" || entry.status_code == "unversioned")
            {
                Ok(Vec::new())
            } else {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

pub async fn compare_contents(
    workspace: &str,
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
) -> Result<CompareContents, SvnError> {
    let (original, modified) = compare_bytes(workspace, file, old_rev, new_rev).await?;
    let decode = |bytes| String::from_utf8(bytes).map_err(|e| SvnError::ParseError(e.to_string()));
    Ok(CompareContents {
        original: decode(original)?,
        modified: decode(modified)?,
    })
}

pub async fn compare_bytes(
    workspace: &str,
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
) -> Result<(Vec<u8>, Vec<u8>), SvnError> {
    let file = normalize_workspace_diff_file(workspace, file)?;
    if old_rev.is_none() && new_rev.is_some() {
        return Err(SvnError::InvalidArguments(
            "Missing original revision".into(),
        ));
    }
    if let Some(old) = old_rev {
        let (old, new) = new_rev.map_or((old.saturating_sub(1), old), |new| (old, new));
        if let Some(pair) = local_pair(workspace, &file, old, new) {
            if let (Ok(original), Ok(modified)) = (fs::read(pair.original), fs::read(pair.modified))
            {
                return Ok((original, modified));
            }
        }
        let (old, new) = (old.to_string(), new.to_string());
        let (original, modified) = tokio::join!(
            revision_bytes(workspace, &file, &old, &old),
            revision_bytes(workspace, &file, &new, &new)
        );
        let (original, modified) = (original?, modified?);
        return Ok((original, modified));
    }
    let local = Path::new(workspace).join(&file);
    let modified = match fs::metadata(&local) {
        Ok(_) => {
            let target = resolve_workspace_file_path(workspace, &file)?;
            fs::read(target).map_err(|error| SvnError::CommandFailed(error.to_string()))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(SvnError::CommandFailed(error.to_string())),
    };
    let original = revision_bytes(workspace, &file, "BASE", "").await?;
    Ok((original, modified))
}

fn image_mime(file: &str) -> Option<&'static str> {
    match Path::new(file)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Some("image/png"),
        "jpg" | "jpeg" | "jfif" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "svg" => Some("image/svg+xml"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

fn binary_extension(file: &str) -> bool {
    let extension = Path::new(file)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "odt"
            | "ods"
            | "odp"
            | "pdf"
            | "rtf"
            | "zip"
            | "gz"
            | "7z"
            | "rar"
            | "tar"
            | "exe"
            | "dll"
            | "dylib"
            | "so"
            | "bin"
            | "mp3"
            | "mp4"
            | "wav"
            | "mov"
            | "avi"
            | "tif"
            | "tiff"
            | "heic"
            | "psd"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
    )
}

fn is_text(bytes: &[u8]) -> bool {
    // The fixed-size sample may end in the middle of a UTF-8 character.
    (match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) => bytes.len() == 8192 && error.error_len().is_none(),
    }) && !bytes
        .iter()
        .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\n' | b'\r' | b'\t' | 12))
}

async fn local_update_diff(workspace: &str, file: &str, old: u64, new: u64) -> Option<String> {
    let pair = local_pair(workspace, file, old, new)?;
    // Unversioned diff targets have no SVN properties. Preserve SVN's binary
    // and special-file handling by checking local BASE metadata first.
    let target = super::operations::normalize_svn_target(&pair.path);
    let properties = execute_svn(
        &["proplist", "--xml", "-r", "BASE", "--", &target],
        Some(workspace),
    )
    .await
    .ok()?;
    if properties.contains("svn:mime-type") || properties.contains("svn:special") {
        return None;
    }
    let left = super::operations::normalize_svn_target(pair.original.to_str()?);
    let right = super::operations::normalize_svn_target(pair.modified.to_str()?);
    let patch = execute_svn(
        &[
            "diff",
            "--internal-diff",
            "--old",
            &left,
            "--new",
            &right,
            "--",
        ],
        Some(workspace),
    )
    .await
    .ok()?;
    // Replace unversioned checksum names with the same revision headers as
    // a repository diff. Fall back for unrecognized output or binary data.
    let body = patch.splitn(5, '\n').nth(4)?;
    if !body.starts_with("@@ ") {
        return None;
    }
    let name = Path::new(&pair.path).file_name()?.to_str()?;
    let eol = if patch.split_once('\n')?.0.ends_with('\r') {
        "\r\n"
    } else {
        "\n"
    };
    Some(format!("Index: {name}{eol}==================================================================={eol}--- {name}\t(revision {old}){eol}+++ {name}\t(revision {new}){eol}{body}"))
}

pub async fn file_preview(
    workspace: &str,
    file: &str,
    old_rev: Option<u64>,
    new_rev: Option<u64>,
) -> Result<FilePreviewResult, SvnError> {
    let file = normalize_workspace_diff_file(workspace, file)?;
    let historical = old_rev.is_some() || new_rev.is_some();
    let (old_revision, new_revision) = match (old_rev, new_rev) {
        (Some(old), Some(new)) => (old, new),
        (Some(change), None) => (change.saturating_sub(1), change),
        (None, Some(_)) => {
            return Err(SvnError::InvalidArguments(
                "新版本不能在没有旧版本的情况下单独指定".to_string(),
            ))
        }
        (None, None) => (0, 0),
    };
    let mut preview = FilePreviewResult {
        result: DiffResult {
            path: file.clone(),
            diff: String::new(),
            old_revision,
            new_revision,
        },
        preview_kind: "text",
        image_data: None,
        can_open: false,
    };
    let mut verified_local_text = false;
    if !historical {
        let local = Path::new(workspace).join(&file);
        // Missing/deleted paths still need an SVN diff; other I/O errors must surface.
        match fs::metadata(&local) {
            Ok(_) => {
                let target = resolve_workspace_file_path(workspace, &file)?;
                preview.can_open = true;
                if target.is_dir() {
                    preview.preview_kind = "directory";
                    return Ok(preview);
                }
                if let Some(mime) = image_mime(&file) {
                    let bytes =
                        fs::read(&target).map_err(|e| SvnError::CommandFailed(e.to_string()))?;
                    preview.preview_kind = "image";
                    preview.image_data =
                        Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)));
                    return Ok(preview);
                }
                if binary_extension(&file) {
                    preview.preview_kind = "binary";
                    return Ok(preview);
                }
                let mut bytes = [0; 8192];
                let mut input =
                    fs::File::open(&target).map_err(|e| SvnError::CommandFailed(e.to_string()))?;
                let mut length = 0;
                while length < bytes.len() {
                    let read = input
                        .read(&mut bytes[length..])
                        .map_err(|e| SvnError::CommandFailed(e.to_string()))?;
                    if read == 0 {
                        break;
                    }
                    length += read;
                }
                if !is_text(&bytes[..length]) {
                    preview.preview_kind = "binary";
                    return Ok(preview);
                }
                verified_local_text = true;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(SvnError::CommandFailed(error.to_string())),
        }
    }
    // A numeric peg belongs to SVN, not to the file extension.
    let type_path = if historical && file.contains("://") {
        file.rsplit_once('@')
            .filter(|(_, peg)| peg.parse::<u64>().is_ok())
            .map_or(file.as_str(), |(path, _)| path)
    } else {
        file.as_str()
    };
    if binary_extension(type_path) || image_mime(type_path).is_some() {
        preview.preview_kind = "binary";
        return Ok(preview);
    }
    if historical {
        if let Some(patch) = local_update_diff(workspace, &file, old_revision, new_revision).await {
            preview.result.diff = patch;
            return Ok(preview);
        }
    }
    // SVN may mark UTF-8 documents as application/octet-stream. Only override
    // that metadata after inspecting local content; binary previews stay blocked.
    preview.result =
        diff_with_text_override(workspace, &file, old_rev, new_rev, verified_local_text).await?;
    if preview
        .result
        .diff
        .lines()
        .any(|line| line == "Cannot display: file marked as a binary type.")
    {
        // The working copy may be a different branch. Inspect both historical
        // sides at the original peg before overriding SVN's MIME classification.
        if historical {
            let (original, modified) = compare_bytes(workspace, &file, old_rev, new_rev).await?;
            if is_text(&original)
                && is_text(&modified)
                && !(original.is_empty() && modified.is_empty())
            {
                preview.result =
                    diff_with_text_override(workspace, &file, old_rev, new_rev, true).await?;
                return Ok(preview);
            }
        }
        preview.preview_kind = "binary";
        preview.result.diff.clear();
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_targets_preserve_url_pegs_and_escape_literal_at_signs() {
        assert_eq!(
            comparison_target("https://user@host/repo/file.php@3213", "3212"),
            "https://user@host/repo/file.php@3213"
        );
        assert_eq!(
            comparison_target("https://user@host/repo/file.php", "3212"),
            "https://user@host/repo/file.php@3212"
        );
        assert_eq!(comparison_target("新增@123", ""), "新增@123@");
    }

    #[test]
    fn distinguishes_text_images_and_binary_content() {
        assert!(is_text("正文\nhello\tworld\r\n".as_bytes()));
        assert!(is_text(b""));
        assert!(!is_text(b"binary\0data"));
        assert!(!is_text(&[0xff, 0xfe]));
        let split_utf8 = format!("{}汉", "a".repeat(8191));
        assert!(is_text(&split_utf8.as_bytes()[..8192]));
        assert!(binary_extension("Report.DOCX"));
        assert_eq!(image_mime("photo.JPG"), Some("image/jpeg"));
        assert_eq!(image_mime("code.ts"), None);
    }

    #[test]
    fn previews_markdown_with_binary_svn_mime_type() {
        use std::process::Command;
        if Command::new("svn").arg("--version").output().is_err()
            || Command::new("svnadmin").arg("--version").output().is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "stonesvn-markdown-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let run = |program: &str, args: &[&str]| {
            let output = Command::new(program)
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run("svnadmin", &["create", "repo"]);
        let url = format!(
            "file:///{}",
            root.join("repo")
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        run("svn", &["checkout", &url, "wc"]);
        let file = root.join("wc/README.md");
        fs::write(&file, "# Before\n").unwrap();
        run("svn", &["add", "wc/README.md"]);
        run(
            "svn",
            &[
                "propset",
                "svn:mime-type",
                "application/octet-stream",
                "wc/README.md",
            ],
        );
        run("svn", &["commit", "wc", "-m", "fixture"]);
        fs::write(&file, "# After 正文\n").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime
            .block_on(file_preview(
                root.join("wc").to_str().unwrap(),
                "README.md",
                None,
                None,
            ))
            .unwrap();
        assert_eq!(result.preview_kind, "text");
        assert!(result.result.diff.contains("+# After 正文"));
        assert!(result.result.diff.contains("-# Before"));
        let workspace = root.join("wc");
        let workspace = workspace.to_str().unwrap();
        let pair = runtime
            .block_on(compare_contents(workspace, "README.md", None, None))
            .unwrap();
        assert_eq!(pair.original, "# Before\n");
        assert_eq!(pair.modified, "# After 正文\n");
        let pair = runtime
            .block_on(compare_contents(workspace, "README.md", Some(1), None))
            .unwrap();
        assert_eq!(pair.original, "");
        assert_eq!(pair.modified, "# Before\n");
        let historical_url = format!("{url}/README.md@1");
        let pair = runtime
            .block_on(compare_contents(workspace, &historical_url, Some(1), None))
            .unwrap();
        assert_eq!(pair.original, "");
        assert_eq!(pair.modified, "# Before\n");

        fs::write(root.join("wc/新增@文件.txt"), "new\n").unwrap();
        let pair = runtime
            .block_on(compare_contents(workspace, "新增@文件.txt", None, None))
            .unwrap();
        assert_eq!(pair.original, "");
        assert_eq!(pair.modified, "new\n");
        run("svn", &["add", "wc/新增@文件.txt@"]);
        let pair = runtime
            .block_on(compare_contents(workspace, "新增@文件.txt", None, None))
            .unwrap();
        assert_eq!(pair.original, "");
        assert_eq!(pair.modified, "new\n");
        fs::remove_file(&file).unwrap();
        let pair = runtime
            .block_on(compare_contents(workspace, "README.md", None, None))
            .unwrap();
        assert_eq!(pair.original, "# Before\n");
        assert_eq!(pair.modified, "");
        fs::write(&file, b"binary\0data").unwrap();
        let result = runtime
            .block_on(file_preview(
                root.join("wc").to_str().unwrap(),
                "README.md",
                None,
                None,
            ))
            .unwrap();
        assert_eq!(result.preview_kind, "binary");
        // A branch revision is addressed by its repository URL, even when
        // the corresponding file does not exist in this working copy.
        run(
            "svn",
            &["mkdir", &format!("{url}/branches"), "-m", "branches"],
        );
        run("svn", &["checkout", &format!("{url}/branches"), "other"]);
        let php = root.join("other/view.php");
        fs::write(&php, "<?php echo 'before';\n").unwrap();
        run("svn", &["add", "other/view.php"]);
        run(
            "svn",
            &[
                "propset",
                "svn:mime-type",
                "application/octet-stream",
                "other/view.php",
            ],
        );
        run("svn", &["commit", "other", "-m", "add template"]);
        fs::write(&php, "<?php echo '修改';\n").unwrap();
        run("svn", &["commit", "other", "-m", "edit template"]);
        let target = format!("{url}/branches/view.php@4");
        let preview = runtime
            .block_on(file_preview(workspace, &target, Some(4), None))
            .unwrap();
        assert_eq!(preview.preview_kind, "text");
        assert!(preview.result.diff.contains("-<?php echo 'before';"));
        assert!(preview.result.diff.contains("+<?php echo '修改';"));
        let pair = runtime
            .block_on(compare_contents(workspace, &target, Some(4), None))
            .unwrap();
        assert_eq!(pair.modified, "<?php echo '修改';\n");
        fs::write(&php, b"binary\0data").unwrap();
        run("svn", &["commit", "other", "-m", "binary"]);
        let binary = runtime
            .block_on(file_preview(
                workspace,
                &format!("{url}/branches/view.php@5"),
                Some(4),
                Some(5),
            ))
            .unwrap();
        assert_eq!(binary.preview_kind, "binary");
        assert!(binary.result.diff.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn previews_directories_images_and_documents_without_svn_or_lossy_text() {
        let root = std::env::temp_dir().join(format!(
            "orcasvn-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("directory")).unwrap();
        fs::write(root.join("image.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(root.join("report.docx"), b"PK\0binary").unwrap();
        fs::write(root.join("unknown"), b"\0binary").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let workspace = root.to_str().unwrap();
            for (file, kind) in [
                ("directory", "directory"),
                ("image.png", "image"),
                ("report.docx", "binary"),
                ("unknown", "binary"),
            ] {
                let result = file_preview(workspace, file, None, None).await.unwrap();
                assert_eq!(result.preview_kind, kind);
                assert!(result.result.diff.is_empty());
                assert!(result.can_open);
                if kind == "image" {
                    assert_eq!(
                        result.image_data.unwrap(),
                        "data:image/png;base64,iVBORw0KGgo="
                    );
                }
            }
            let historical = file_preview(workspace, "image.png", Some(1), Some(2))
                .await
                .unwrap();
            assert_eq!(historical.preview_kind, "binary");
            assert!(historical.image_data.is_none());
            assert!(!historical.can_open);
        });
        fs::remove_dir_all(root).unwrap();
    }
}
