use super::executor::{cat_bytes, execute_svn, SvnError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub struct BlameLine {
    pub revision: u64,
    pub author: String,
    pub date: String,
    pub line: String,
}

#[derive(Deserialize)]
struct Blame {
    target: Target,
}
#[derive(Deserialize)]
struct Target {
    #[serde(default, rename = "entry")]
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "@line-number")]
    number: usize,
    commit: Commit,
}
#[derive(Deserialize)]
struct Commit {
    #[serde(rename = "@revision")]
    revision: u64,
    #[serde(default)]
    author: String,
    #[serde(default)]
    date: String,
}

fn join_lines(xml: &str, text: &str) -> Result<Vec<BlameLine>, SvnError> {
    let data: Blame =
        quick_xml::de::from_str(xml).map_err(|e| SvnError::ParseError(e.to_string()))?;
    let entries = data.target.entries;
    if entries.len() != text.lines().count() {
        return Err(SvnError::ParseError(
            "SVN annotation line count mismatch".into(),
        ));
    }
    entries
        .into_iter()
        .zip(text.lines())
        .enumerate()
        .map(|(index, (entry, line))| {
            if entry.number != index + 1 {
                return Err(SvnError::ParseError("Invalid SVN line number".into()));
            }
            let Commit {
                revision,
                author,
                date,
            } = entry.commit;
            Ok(BlameLine {
                revision,
                author,
                date,
                line: line.to_owned(),
            })
        })
        .collect()
}

// Always pair annotations with repository content, never unsaved local edits.
pub async fn blame(
    workspace: &str,
    file: &str,
    revision: Option<u64>,
) -> Result<Vec<BlameLine>, SvnError> {
    let file = super::operations::normalize_workspace_diff_file(workspace, file)?;
    if revision == Some(0) || (revision.is_none() && file.contains("://")) {
        return Err(SvnError::InvalidArguments("Invalid blame revision".into()));
    }
    let rev = revision.map_or_else(|| "BASE".to_string(), |r| r.to_string());
    let target =
        super::preview::comparison_target(&file, if file.contains("://") { &rev } else { "BASE" });
    let range = format!("1:{rev}");
    let annotations = ["blame", "--xml", "-r", &range, "--", &target];
    let content = ["cat", "-r", &rev, "--", &target];
    let (xml, bytes) = tokio::try_join!(
        execute_svn(&annotations, Some(workspace)),
        cat_bytes(&content, workspace)
    )?;
    let text = std::str::from_utf8(&bytes).map_err(|e| SvnError::ParseError(e.to_string()))?;
    join_lines(&xml, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotations_preserve_long_authors_empty_lines_and_indentation() {
        let xml = r#"<blame><target><entry line-number="1"><commit revision="3"><author>developer_longname</author><date>2026-01-01</date></commit></entry><entry line-number="2"><commit revision="5"/></entry></target></blame>"#;
        let lines = join_lines(xml, "    code  \r\n\r\n").unwrap();
        assert_eq!(lines[0].author, "developer_longname");
        assert_eq!(lines[0].line, "    code  ");
        assert_eq!(lines[1].line, "");
        assert!(join_lines(xml, "short").is_err());
        assert!(join_lines("<blame><target/></blame>", "")
            .unwrap()
            .is_empty());
    }
}
