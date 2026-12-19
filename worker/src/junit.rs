use sha2::Digest as _;

const WORKSPACE_WALK_DEPTH_MAX: usize = 16;
const WORKSPACE_WALK_ENTRIES_MAX: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedJunitFile {
    pub relative_path: String,
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
}

#[derive(Debug, Default)]
pub struct CollectionResult {
    pub files: Vec<CollectedJunitFile>,
    pub warnings: Vec<String>,
}

#[must_use]
pub fn collect_junit_files(
    workspace_root: &std::path::Path,
    patterns: &[crate::config::JunitReportPattern],
) -> CollectionResult {
    let mut result = CollectionResult::default();
    if patterns.is_empty() {
        return result;
    }
    let Ok(canonical_root) = std::fs::canonicalize(workspace_root) else {
        result.warnings.push("Could not resolve workspace root for JUnit collection.".to_owned());
        return result;
    };

    let mut candidates = Vec::new();
    let mut stack = vec![(canonical_root.clone(), String::new(), 0_usize)];
    let mut visited: usize = 0;

    while let Some((dir, rel_prefix, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > WORKSPACE_WALK_ENTRIES_MAX {
                result.warnings.push(format!(
                    "Stopped JUnit workspace scan after {WORKSPACE_WALK_ENTRIES_MAX} entries."
                ));
                stack.clear();
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            if name_str == ".git" {
                continue;
            }
            let rel_path = if rel_prefix.is_empty() {
                name_str.to_owned()
            } else {
                format!("{rel_prefix}/{name_str}")
            };
            let full_path = entry.path();
            if file_type.is_dir() {
                if depth < WORKSPACE_WALK_DEPTH_MAX
                    && patterns.iter().any(|pattern| {
                        crate::path_glob::directory_may_hold_match(pattern.as_str(), &rel_path)
                    })
                {
                    stack.push((full_path, rel_path, depth + 1));
                }
            } else if file_type.is_file()
                && patterns
                    .iter()
                    .any(|pattern| crate::path_glob::matches(pattern.as_str(), &rel_path))
            {
                candidates.push((rel_path, full_path));
            }
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.dedup_by(|a, b| a.0 == b.0);

    if candidates.is_empty() {
        let list: Vec<&str> =
            patterns.iter().map(crate::config::JunitReportPattern::as_str).collect();
        result.warnings.push(format!(
            "No JUnit XML files matched configured junit_reports patterns: {}",
            list.join(", ")
        ));
        return result;
    }

    let mut total_bytes: usize = 0;
    for (rel_path, full_path) in candidates {
        if result.files.len() >= artifacts::junit::JUNIT_FILES_PER_JOB_MAX {
            result.warnings.push(format!(
                "Reached maximum of {} JUnit XML files per job; ignoring remaining matches.",
                artifacts::junit::JUNIT_FILES_PER_JOB_MAX
            ));
            break;
        }
        let Ok(canonical_file) = std::fs::canonicalize(&full_path) else {
            result.warnings.push(format!("Could not resolve JUnit file `{rel_path}`."));
            continue;
        };
        if !canonical_file.starts_with(&canonical_root) {
            result
                .warnings
                .push(format!("Rejected JUnit file `{rel_path}` outside job workspace."));
            continue;
        }
        match read_bounded_file(&canonical_file, artifacts::junit::JUNIT_XML_BYTES_MAX) {
            Ok(Some(bytes)) => {
                if total_bytes.saturating_add(bytes.len()) > artifacts::junit::JUNIT_TOTAL_BYTES_MAX
                {
                    result.warnings.push(format!(
                        "Skipping JUnit file `{rel_path}`: total upload size exceeds {} bytes.",
                        artifacts::junit::JUNIT_TOTAL_BYTES_MAX
                    ));
                    continue;
                }
                total_bytes = total_bytes.saturating_add(bytes.len());
                let sha256: [u8; 32] = sha2::Sha256::digest(&bytes).into();
                result.files.push(CollectedJunitFile { relative_path: rel_path, bytes, sha256 });
            },
            Ok(None) => {
                result.warnings.push(format!(
                    "Skipping JUnit file `{rel_path}`: exceeds maximum size of {} bytes.",
                    artifacts::junit::JUNIT_XML_BYTES_MAX
                ));
            },
            Err(error) => {
                result.warnings.push(format!("Could not read JUnit file `{rel_path}`: {error}"));
            },
        }
    }

    result
}

fn read_bounded_file(path: &std::path::Path, max_bytes: usize) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read as _;

    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Ok(None);
    }
    let meta_len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if meta_len > max_bytes {
        return Ok(None);
    }
    let cap = u64::try_from(max_bytes + 1).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(meta_len);
    file.take(cap).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Ok(None);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("garimpo-worker-junit-{}-{seq}-{label}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn collects_matching_files_skips_symlinks_and_caps_oversized_files() {
        let dir = TempDir::new("collect");
        let outside = TempDir::new("outside");
        let reports = dir.0.join("reports");
        std::fs::create_dir_all(&reports).unwrap();
        std::fs::write(reports.join("unit.xml"), b"<testsuite name=\"unit\"/>").unwrap();
        std::fs::write(outside.0.join("secret.xml"), b"<testsuite name=\"secret\"/>").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.0.join("secret.xml"), reports.join("link.xml")).unwrap();

        let oversized = vec![b'a'; artifacts::junit::JUNIT_XML_BYTES_MAX + 1];
        std::fs::write(reports.join("huge.xml"), oversized).unwrap();

        let patterns =
            vec![crate::config::JunitReportPattern::parse("test", "reports/*.xml").unwrap()];
        let collected = crate::junit::collect_junit_files(&dir.0, &patterns);
        assert_eq!(collected.files.len(), 1);
        assert_eq!(collected.files[0].relative_path, "reports/unit.xml");
        assert!(
            collected.warnings.iter().any(|w| w.contains("huge.xml")),
            "expected oversized warning, got {:?}",
            collected.warnings
        );
    }
}
