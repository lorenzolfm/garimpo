use std::io::Read as _;

pub const GARIMPO_STEP_SUMMARY_ENV: &str = "GARIMPO_STEP_SUMMARY";
pub const GITHUB_STEP_SUMMARY_ENV: &str = "GITHUB_STEP_SUMMARY";
pub const GARIMPO_ANNOTATIONS_DIR_ENV: &str = "GARIMPO_ANNOTATIONS_DIR";
pub const GARIMPO_REPLACES_WORKER_ENV: &str = "GARIMPO_REPLACES_WORKER";
pub const CONTAINER_SUMMARY_MOUNT_DIR: &str = "/run/garimpo-summary";
pub const STEP_SUMMARY_FILE_NAME: &str = "step-summary.md";
pub const ANNOTATIONS_SUBDIR_NAME: &str = "annotations";
const REPLACES_WORKER_FILE_NAME: &str = "replaces-worker";
pub const STEP_SUMMARY_ANNOTATION_CONTEXT: &str = "step-summary";

pub const STEP_SUMMARY_MAX_BYTES: usize = 1_048_576;
pub const ANNOTATION_MAX_BYTES: usize = 1_048_576;
pub const ANNOTATION_FILES_MAX: usize = 64;
const DIRECTORY_ENTRIES_MAX: usize = 128;
const COLLECTED_BYTES_MAX: usize = 2 * 1024 * 1024;
pub const ANNOTATION_CONTEXT_MAX_LEN: usize = 128;
pub const CHECK_RUN_SUMMARY_MAX_BYTES: usize = crate::secrets::CHECK_RUN_MAX_BYTES;

const TRUNCATION_NOTICE: &str = "\n\n... (truncated to fit size limit)";

const _: () = assert!(STEP_SUMMARY_MAX_BYTES == 1_048_576);
const _: () = assert!(ANNOTATION_MAX_BYTES == 1_048_576);
const _: () = assert!(ANNOTATION_FILES_MAX <= DIRECTORY_ENTRIES_MAX);
const _: () = assert!(STEP_SUMMARY_MAX_BYTES <= COLLECTED_BYTES_MAX);
const _: () = assert!(ANNOTATION_MAX_BYTES <= COLLECTED_BYTES_MAX);
const _: () = assert!(CHECK_RUN_SUMMARY_MAX_BYTES == 65_535);
const _: () = assert!(TRUNCATION_NOTICE.len() < CHECK_RUN_SUMMARY_MAX_BYTES);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AnnotationStyle {
    Info,
    Success,
    Warning,
    Error,
}

impl AnnotationStyle {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "info" => Some(Self::Info),
            "success" => Some(Self::Success),
            "warning" | "warn" => Some(Self::Warning),
            "error" | "err" => Some(Self::Error),
            _ => None,
        }
    }

    #[must_use]
    pub fn to_proto(self) -> i32 {
        match self {
            Self::Info => crate::proto::AnnotationStyle::Info.into(),
            Self::Success => crate::proto::AnnotationStyle::Success.into(),
            Self::Warning => crate::proto::AnnotationStyle::Warning.into(),
            Self::Error => crate::proto::AnnotationStyle::Error.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedAnnotation {
    pub context: String,
    pub style: AnnotationStyle,
    pub markdown: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollectedStepSummary {
    pub custom_summary: Option<String>,
    pub annotations: Vec<CollectedAnnotation>,
}

impl CollectedStepSummary {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.custom_summary.is_none() && self.annotations.is_empty()
    }

    #[must_use]
    pub fn all_annotations_for_upload(&self) -> Vec<CollectedAnnotation> {
        assert!(self.annotations.len() <= ANNOTATION_FILES_MAX);
        let mut out = self.annotations.clone();
        if let Some(summary) = &self.custom_summary
            && !out.iter().any(|item| item.context == STEP_SUMMARY_ANNOTATION_CONTEXT)
            && out.len() < ANNOTATION_FILES_MAX
        {
            out.push(CollectedAnnotation {
                context: STEP_SUMMARY_ANNOTATION_CONTEXT.to_owned(),
                style: AnnotationStyle::Info,
                markdown: summary.clone(),
            });
        }
        assert!(out.len() <= ANNOTATION_FILES_MAX);
        out
    }
}

#[derive(Debug, Clone)]
pub struct StepSummaryWorkspace {
    root_dir: std::path::PathBuf,
    root: std::sync::Arc<std::os::fd::OwnedFd>,
    summary_file: std::path::PathBuf,
    annotations_dir: std::path::PathBuf,
}

impl StepSummaryWorkspace {
    pub fn prepare(base_dir: &std::path::Path) -> std::io::Result<Self> {
        let root_dir = base_dir.join("summary");
        let annotations_dir = root_dir.join(ANNOTATIONS_SUBDIR_NAME);
        let summary_file = root_dir.join(STEP_SUMMARY_FILE_NAME);
        if root_dir.exists() {
            std::fs::remove_dir_all(&root_dir)?;
        }
        std::fs::create_dir_all(&annotations_dir)?;
        std::fs::File::create_new(&summary_file)?;
        let root = std::sync::Arc::new(rustix::fs::open(
            &root_dir,
            DIRECTORY_FLAGS,
            rustix::fs::Mode::empty(),
        )?);
        Ok(Self { root_dir, root, summary_file, annotations_dir })
    }

    #[must_use]
    pub fn root_dir(&self) -> &std::path::Path {
        &self.root_dir
    }

    #[must_use]
    pub fn summary_file(&self) -> &std::path::Path {
        &self.summary_file
    }

    #[must_use]
    pub fn annotations_dir(&self) -> &std::path::Path {
        &self.annotations_dir
    }

    #[must_use]
    pub fn env_vars(&self, is_container: bool) -> [(&'static str, String); 3] {
        let (summary_path, annotations_path) = if is_container {
            (
                format!("{CONTAINER_SUMMARY_MOUNT_DIR}/{STEP_SUMMARY_FILE_NAME}"),
                format!("{CONTAINER_SUMMARY_MOUNT_DIR}/{ANNOTATIONS_SUBDIR_NAME}"),
            )
        } else {
            (
                self.summary_file.to_string_lossy().into_owned(),
                self.annotations_dir.to_string_lossy().into_owned(),
            )
        };
        [
            (GARIMPO_STEP_SUMMARY_ENV, summary_path.clone()),
            (GITHUB_STEP_SUMMARY_ENV, summary_path),
            (GARIMPO_ANNOTATIONS_DIR_ENV, annotations_path),
        ]
    }

    #[must_use]
    pub const fn forwarded_env_keys() -> [&'static str; 3] {
        [GARIMPO_STEP_SUMMARY_ENV, GITHUB_STEP_SUMMARY_ENV, GARIMPO_ANNOTATIONS_DIR_ENV]
    }

    #[must_use]
    pub fn replaces_worker_env_var(&self, is_container: bool) -> (&'static str, String) {
        let path = if is_container {
            format!("{CONTAINER_SUMMARY_MOUNT_DIR}/{REPLACES_WORKER_FILE_NAME}")
        } else {
            self.root_dir.join(REPLACES_WORKER_FILE_NAME).to_string_lossy().into_owned()
        };
        (GARIMPO_REPLACES_WORKER_ENV, path)
    }

    #[must_use]
    pub fn step_replaces_worker(&self) -> bool {
        let no_follow = rustix::fs::AtFlags::SYMLINK_NOFOLLOW;
        let found = rustix::fs::statat(&self.root, REPLACES_WORKER_FILE_NAME, no_follow);
        !matches!(found, Err(rustix::io::Errno::NOENT))
    }

    pub fn container_mount_arg(&self) -> Result<String, String> {
        let rendered = self.root_dir.display().to_string();
        if rendered.contains(':') || rendered.contains('\0') {
            return Err(rendered);
        }
        Ok(format!("{rendered}:{CONTAINER_SUMMARY_MOUNT_DIR}:rw"))
    }

    #[must_use]
    pub fn collect(&self, masker: &crate::secrets::SecretMasker) -> CollectedStepSummary {
        let custom_summary =
            read_regular_file_bounded(&self.root, STEP_SUMMARY_FILE_NAME, STEP_SUMMARY_MAX_BYTES)
                .and_then(|(bytes, truncated)| {
                    sanitize_markdown(&bytes, truncated, STEP_SUMMARY_MAX_BYTES, masker)
                });
        let annotations = collect_annotations_dir(&self.root, custom_summary.as_deref(), masker);
        CollectedStepSummary { custom_summary, annotations }
    }
}

#[derive(serde::Deserialize)]
struct RawJsonAnnotation {
    context: Option<String>,
    style: Option<String>,
    markdown: String,
}

const DIRECTORY_FLAGS: rustix::fs::OFlags = rustix::fs::OFlags::RDONLY
    .union(rustix::fs::OFlags::DIRECTORY)
    .union(rustix::fs::OFlags::NOFOLLOW)
    .union(rustix::fs::OFlags::CLOEXEC);

fn collect_annotations_dir(
    root: &std::os::fd::OwnedFd,
    summary: Option<&str>,
    masker: &crate::secrets::SecretMasker,
) -> Vec<CollectedAnnotation> {
    let Ok(dir) = rustix::fs::openat(
        root,
        ANNOTATIONS_SUBDIR_NAME,
        DIRECTORY_FLAGS,
        rustix::fs::Mode::empty(),
    ) else {
        return Vec::new();
    };
    let Ok(entries) = rustix::fs::Dir::read_from(&dir) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for (index, entry) in entries.take(DIRECTORY_ENTRIES_MAX + 3).enumerate() {
        if index == DIRECTORY_ENTRIES_MAX + 2 {
            return Vec::new();
        }
        let Ok(entry) = entry else {
            return Vec::new();
        };
        if let Ok(name) = entry.file_name().to_str()
            && !matches!(name, "." | "..")
        {
            if names.len() == DIRECTORY_ENTRIES_MAX {
                return Vec::new();
            }
            names.push(name.to_owned());
        }
    }
    assert!(names.len() <= DIRECTORY_ENTRIES_MAX);
    names.sort();
    let limit = ANNOTATION_FILES_MAX - usize::from(summary.is_some());
    let mut collected_bytes = summary.map_or(0, str::len);
    assert!(collected_bytes <= COLLECTED_BYTES_MAX);
    let mut by_context: std::collections::BTreeMap<String, CollectedAnnotation> =
        std::collections::BTreeMap::new();
    for file_name in names {
        let Some((bytes, truncated)) =
            read_regular_file_bounded(&dir, &file_name, ANNOTATION_MAX_BYTES)
        else {
            continue;
        };
        let Some(parsed) = parse_annotation_file(&file_name, &bytes, truncated, masker) else {
            continue;
        };
        if summary.is_some() && parsed.context == STEP_SUMMARY_ANNOTATION_CONTEXT {
            continue;
        }
        let previous = by_context.get(&parsed.context);
        if previous.is_none() && by_context.len() == limit {
            continue;
        }
        let previous_bytes = previous.map_or(0, |item| item.markdown.len());
        assert!(previous_bytes <= collected_bytes);
        let next_bytes = collected_bytes - previous_bytes + parsed.markdown.len();
        if next_bytes <= COLLECTED_BYTES_MAX {
            collected_bytes = next_bytes;
            by_context.insert(parsed.context.clone(), parsed);
        }
    }
    assert!(by_context.len() <= limit);
    assert!(collected_bytes <= COLLECTED_BYTES_MAX);
    by_context.into_values().collect()
}

fn strip_ascii_extension<'a>(file_name: &'a str, extensions: &[&str]) -> &'a str {
    let Some(ext) = std::path::Path::new(file_name).extension().and_then(std::ffi::OsStr::to_str)
    else {
        return file_name;
    };
    if extensions.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate)) {
        let stem_len = file_name.len() - ext.len() - 1;
        return &file_name[..stem_len];
    }
    file_name
}

fn parse_annotation_file(
    file_name: &str,
    bytes: &[u8],
    truncated: bool,
    masker: &crate::secrets::SecretMasker,
) -> Option<CollectedAnnotation> {
    if std::path::Path::new(file_name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        if truncated {
            return None;
        }
        let raw_str = std::str::from_utf8(bytes).ok()?;
        let parsed: RawJsonAnnotation = serde_json::from_str(raw_str).ok()?;
        let style = match parsed.style.as_deref() {
            Some(raw) => AnnotationStyle::parse(raw)?,
            None => AnnotationStyle::Info,
        };
        let raw_context = parsed
            .context
            .as_deref()
            .unwrap_or_else(|| strip_ascii_extension(file_name, &["json"]));
        let context = sanitize_context(raw_context, masker)?;
        let markdown =
            sanitize_markdown(parsed.markdown.as_bytes(), false, ANNOTATION_MAX_BYTES, masker)?;
        return Some(CollectedAnnotation { context, style, markdown });
    }

    let stem = strip_ascii_extension(file_name, &["md", "markdown", "txt"]);
    let (style, raw_context) = match stem.split_once('.') {
        Some((prefix, rest)) if !rest.is_empty() => match AnnotationStyle::parse(prefix) {
            Some(parsed_style) => (parsed_style, rest),
            None => (AnnotationStyle::Info, stem),
        },
        _ => (AnnotationStyle::Info, stem),
    };
    let context = sanitize_context(raw_context, masker)?;
    let markdown = sanitize_markdown(bytes, truncated, ANNOTATION_MAX_BYTES, masker)?;
    Some(CollectedAnnotation { context, style, markdown })
}

fn read_regular_file_bounded(
    dir: &std::os::fd::OwnedFd,
    name: &str,
    max_bytes: usize,
) -> Option<(Vec<u8>, bool)> {
    use std::os::unix::fs::MetadataExt as _;

    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::NONBLOCK
        | rustix::fs::OFlags::CLOEXEC;
    let file =
        std::fs::File::from(rustix::fs::openat(dir, name, flags, rustix::fs::Mode::empty()).ok()?);
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return None;
    }
    let read_limit = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let mut buffer = Vec::new();
    file.take(read_limit).read_to_end(&mut buffer).ok()?;
    let truncated = buffer.len() > max_bytes;
    if truncated {
        buffer.truncate(max_bytes);
    }
    assert!(buffer.len() <= max_bytes);
    Some((buffer, truncated))
}

#[must_use]
pub fn sanitize_context(raw: &str, masker: &crate::secrets::SecretMasker) -> Option<String> {
    let redacted = masker.mask_str(raw);
    let cleaned = crate::secrets::strip_ansi(&redacted);
    let sanitized = masker.mask_str(&cleaned);
    let mut out = String::with_capacity(sanitized.len().min(ANNOTATION_CONTEXT_MAX_LEN));
    for byte in sanitized.bytes() {
        if out.len() >= ANNOTATION_CONTEXT_MAX_LEN {
            break;
        }
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'-') {
            out.push(char::from(byte));
        } else if byte.is_ascii_whitespace() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    assert!(trimmed.len() <= ANNOTATION_CONTEXT_MAX_LEN);
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

fn trim_incomplete_utf8_tail(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => &bytes[..error.valid_up_to()],
        Ok(_) | Err(_) => bytes,
    }
}

#[must_use]
pub fn sanitize_markdown(
    bytes: &[u8],
    was_truncated: bool,
    max_bytes: usize,
    masker: &crate::secrets::SecretMasker,
) -> Option<String> {
    let lossy = String::from_utf8_lossy(trim_incomplete_utf8_tail(bytes));
    let no_nul = lossy.replace('\0', "");
    let masked_first = masker.mask_str(&no_nul);
    let no_ansi = crate::secrets::strip_ansi(&masked_first);
    let redacted = if was_truncated {
        let safe = masker.new_stream().push(no_ansi.as_bytes());
        String::from_utf8_lossy(trim_incomplete_utf8_tail(&safe)).into_owned()
    } else {
        masker.mask_str(&no_ansi)
    };
    let trimmed = redacted.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bounded = truncate_utf8_with_notice(trimmed, max_bytes, was_truncated);
    assert!(bounded.len() <= max_bytes);
    if bounded.trim().is_empty() { None } else { Some(bounded) }
}

#[must_use]
pub fn distill_check_run_summary(
    base_summary: &str,
    custom_summary: Option<&str>,
    annotations: &[CollectedAnnotation],
    masker: &crate::secrets::SecretMasker,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    let trimmed_base = base_summary.trim();
    if !trimmed_base.is_empty() {
        sections.push(trimmed_base.to_owned());
    }
    if let Some(custom) = custom_summary.map(str::trim).filter(|text| !text.is_empty()) {
        sections.push(custom.to_owned());
    }
    for annotation in annotations {
        let label = annotation.style.as_str().to_ascii_uppercase();
        sections.push(format!(
            "#### [{label}] `{}`\n\n{}",
            annotation.context,
            annotation.markdown.trim()
        ));
    }
    let combined = sections.join("\n\n");
    let no_nul = combined.replace('\0', "");
    let masked_first = masker.mask_str(&no_nul);
    let no_ansi = crate::secrets::strip_ansi(&masked_first);
    let redacted = masker.mask_str(&no_ansi);
    let result = truncate_utf8_with_notice(redacted.trim(), CHECK_RUN_SUMMARY_MAX_BYTES, false);
    assert!(result.len() <= CHECK_RUN_SUMMARY_MAX_BYTES);
    result
}

fn truncate_utf8_with_notice(text: &str, max_bytes: usize, force_notice: bool) -> String {
    if text.len() <= max_bytes && !force_notice {
        return text.to_owned();
    }
    let notice_len = TRUNCATION_NOTICE.len();
    let budget = max_bytes.saturating_sub(notice_len);
    let mut end = text.len().min(budget);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end.saturating_add(notice_len));
    out.push_str(&text[..end]);
    out.push_str(TRUNCATION_NOTICE);
    if out.len() > max_bytes {
        let mut fallback = max_bytes;
        while fallback > 0 && !out.is_char_boundary(fallback) {
            fallback -= 1;
        }
        out.truncate(fallback);
    }
    assert!(out.len() <= max_bytes);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn collects_summary_and_annotations_with_masking_and_deterministic_dedupe() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-summary-test").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();

        let secret = crate::secrets::SecretValue::new("super-secret-token-999");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();

        std::fs::write(
            workspace.summary_file(),
            concat!(
                "| Package | Coverage |\n",
                "|---|---|\n",
                "| worker | 94.2% |\n",
                "Token: super-secret-token-999\n",
            ),
        )
        .unwrap();

        std::fs::write(
            workspace.annotations_dir().join("01-bench.json"),
            r#"{"context":"bench","style":"info","markdown":"initial"}"#,
        )
        .unwrap();
        std::fs::write(
            workspace.annotations_dir().join("02-bench.json"),
            concat!(
                r#"{"context":"bench","style":"warning","#,
                r#""markdown":"regressed +4.2% super-secret-token-999"}"#,
            ),
        )
        .unwrap();
        std::fs::write(
            workspace.annotations_dir().join("success.deploy.md"),
            "Preview ready: [open](https://pr-418.preview.garimpo.dev)\n",
        )
        .unwrap();

        let collected = workspace.collect(&masker);
        let summary = collected.custom_summary.as_deref().unwrap();
        assert!(summary.contains("| worker | 94.2% |"));
        assert!(!summary.contains("super-secret-token-999"));
        assert!(summary.contains(crate::secrets::REDACTED));

        assert_eq!(collected.annotations.len(), 2);
        let bench = collected.annotations.iter().find(|item| item.context == "bench").unwrap();
        assert_eq!(bench.style, super::AnnotationStyle::Warning);
        assert!(bench.markdown.contains("regressed +4.2%"));
        assert!(!bench.markdown.contains("super-secret-token-999"));
        assert!(bench.markdown.contains(crate::secrets::REDACTED));

        let deploy = collected.annotations.iter().find(|item| item.context == "deploy").unwrap();
        assert_eq!(deploy.style, super::AnnotationStyle::Success);
        assert!(deploy.markdown.contains("https://pr-418.preview.garimpo.dev"));
    }

    #[test]
    fn only_a_missing_file_says_that_the_step_leaves_its_worker_alone() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-replaces-worker-file").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();
        assert!(!workspace.step_replaces_worker());

        let allow = |mode| {
            let permissions = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(workspace.root_dir(), permissions).unwrap();
        };
        allow(0o000);
        let unreadable = workspace.step_replaces_worker();
        allow(0o700);
        assert!(unreadable || rustix::process::geteuid().is_root());

        let (_, file) = workspace.replaces_worker_env_var(false);
        std::fs::write(file, "").unwrap();
        assert!(workspace.step_replaces_worker());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_for_summary_and_annotations() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-summary-symlink").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();
        let outside = temp.path().join("outside-secret.txt");
        std::fs::write(&outside, "leaked-content").unwrap();

        std::fs::remove_file(workspace.summary_file()).unwrap();
        std::os::unix::fs::symlink(&outside, workspace.summary_file()).unwrap();
        std::os::unix::fs::symlink(&outside, workspace.annotations_dir().join("leak.md")).unwrap();

        let collected = workspace.collect(&crate::secrets::SecretMasker::empty());
        assert!(collected.custom_summary.is_none());
        assert_eq!(collected.annotations, Vec::new());
    }

    #[test]
    fn summary_keeps_its_slot_and_rejects_hard_links() {
        let temp = crate::nix::TempDirGuard::create("garimpo-summary-limit").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();
        std::fs::write(workspace.summary_file(), "real summary").unwrap();
        let dir = workspace.annotations_dir();
        std::fs::write(dir.join("step-summary.md"), "shadow").unwrap();
        let outside = temp.path().join("private");
        std::fs::write(&outside, "private").unwrap();
        std::fs::hard_link(&outside, dir.join("000.md")).unwrap();
        for index in 0..super::ANNOTATION_FILES_MAX {
            std::fs::write(dir.join(format!("item-{index}.md")), "report").unwrap();
        }
        let collected = workspace.collect(&crate::secrets::SecretMasker::empty());
        let upload = collected.all_annotations_for_upload();
        assert_eq!(upload.len(), super::ANNOTATION_FILES_MAX);
        assert!(upload.iter().any(|item| item.markdown == "real summary"));
        assert!(upload.iter().all(|item| item.markdown != "private"));
    }

    #[test]
    fn truncation_does_not_publish_a_partial_secret() {
        let secret = crate::secrets::SecretValue::new("super-secret-token-999");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let text = format!("{}super-secret-token-", "x".repeat(256));
        let sanitized = super::sanitize_markdown(text.as_bytes(), true, 1024, &masker).unwrap();
        assert!(!sanitized.contains("super"));
        assert!(sanitized.ends_with(super::TRUNCATION_NOTICE));
    }

    #[test]
    fn distills_large_summary_and_annotations_within_check_run_limit() {
        let huge = "x".repeat(200_000);
        let annotations = vec![super::CollectedAnnotation {
            context: "bench".to_owned(),
            style: super::AnnotationStyle::Warning,
            markdown: huge.clone(),
        }];
        let distilled = super::distill_check_run_summary(
            "step passed",
            Some(&huge),
            &annotations,
            &crate::secrets::SecretMasker::empty(),
        );
        assert!(distilled.len() <= super::CHECK_RUN_SUMMARY_MAX_BYTES);
        assert!(distilled.ends_with(super::TRUNCATION_NOTICE));
        assert!(distilled.starts_with("step passed"));
    }

    #[test]
    fn strips_osc_sequences_handles_uppercase_extensions_and_rejects_oversized_json() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-summary-edge").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();
        let dir = workspace.annotations_dir();

        let secret = crate::secrets::SecretValue::new("secret-token-xyz");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();

        std::fs::write(
            dir.join("warning.Drift.MD"),
            concat!(
                "link \x1b]8;;https://evil.example\x07click\x1b]8;;\x07 ",
                "secret-\x1b[31mtoken-xyz\x1b[0m",
            ),
        )
        .unwrap();
        std::fs::write(dir.join("Bench.JSON"), r#"{"style":"success","markdown":"ok"}"#).unwrap();

        let oversized_json = format!(
            r#"{{"context":"huge","style":"info","markdown":"short"}}{}"#,
            " ".repeat(super::ANNOTATION_MAX_BYTES)
        );
        std::fs::write(dir.join("huge.json"), oversized_json).unwrap();

        let collected = workspace.collect(&masker);
        assert_eq!(collected.annotations.len(), 2);

        let drift = collected.annotations.iter().find(|item| item.context == "Drift").unwrap();
        assert_eq!(drift.style, super::AnnotationStyle::Warning);
        assert!(!drift.markdown.contains('\x1b'));
        assert!(!drift.markdown.contains("https://evil.example"));
        assert!(!drift.markdown.contains("secret-token-xyz"));
        assert!(drift.markdown.contains(crate::secrets::REDACTED));

        let bench = collected.annotations.iter().find(|item| item.context == "Bench").unwrap();
        assert_eq!(bench.style, super::AnnotationStyle::Success);
        assert_eq!(bench.markdown, "ok");
    }

    #[test]
    fn skips_annotations_dir_when_entry_limit_is_exceeded() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-summary-dir-cap").unwrap();
        let workspace = super::StepSummaryWorkspace::prepare(temp.path()).unwrap();
        let dir = workspace.annotations_dir();
        for index in 0..=super::DIRECTORY_ENTRIES_MAX {
            std::fs::write(dir.join(format!("item-{index:03}.md")), "note").unwrap();
        }
        let collected = workspace.collect(&crate::secrets::SecretMasker::empty());
        assert_eq!(collected.annotations, Vec::new());
    }
}
