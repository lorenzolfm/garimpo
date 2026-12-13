use base64::Engine as _;
use zeroize::Zeroize as _;

pub const REDACTED: &str = "[REDACTED]";
pub const REDACTED_BYTES: &[u8] = b"[REDACTED]";
pub const CHECK_RUN_MAX_BYTES: usize = 65_535;
pub const DEFAULT_SAFE_PATH: &str = "/run/current-system/sw/bin:/usr/local/bin:/usr/bin:/bin";

const MIN_DERIVED_PATTERN_LEN: usize = 6;
const MIN_MULTILINE_LINE_LEN: usize = 4;

#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue {
    inner: String,
}

impl SecretValue {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self { inner: value.into() }
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.inner
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.inner.as_bytes()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        self.inner.zeroize();
    }
}

impl std::fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(REDACTED)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedSecret {
    pub name: crate::config::SecretName,
    pub value: SecretValue,
    pub allowed_branches: Vec<crate::config::BranchPattern>,
}

impl ScopedSecret {
    #[must_use]
    pub fn is_allowed_for(&self, context: &crate::config::RunContext) -> bool {
        if context.event == crate::config::TriggerEvent::PullRequest {
            return false;
        }
        if self.allowed_branches.is_empty() {
            return false;
        }
        self.allowed_branches.iter().any(|pattern| pattern.matches(&context.ref_name))
    }
}

#[derive(Debug, Clone, Default)]
pub struct SecretStore {
    secrets: std::collections::BTreeMap<crate::config::SecretName, SecretValue>,
}

impl SecretStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: crate::config::SecretName, value: SecretValue) {
        self.secrets.insert(name, value);
    }

    #[must_use]
    pub fn get(&self, name: &crate::config::SecretName) -> Option<&SecretValue> {
        self.secrets.get(name)
    }

    #[must_use]
    pub fn from_scoped_for_context(
        scoped: &[ScopedSecret],
        context: &crate::config::RunContext,
    ) -> Self {
        let mut store = Self::new();
        for secret in scoped {
            if secret.is_allowed_for(context) {
                store.insert(secret.name.clone(), secret.value.clone());
            }
        }
        store
    }

    #[must_use]
    pub fn all_values(&self) -> Vec<&SecretValue> {
        self.secrets.values().collect()
    }
}

#[derive(Debug, Clone)]
pub struct SecretMasker {
    automaton: Option<aho_corasick::AhoCorasick>,
    max_pattern_len: usize,
}

impl SecretMasker {
    #[must_use]
    pub fn empty() -> Self {
        Self { automaton: None, max_pattern_len: 0 }
    }

    #[must_use]
    pub fn from_secrets<'a, I>(secrets: I) -> Self
    where
        I: IntoIterator<Item = &'a SecretValue>,
    {
        let mut patterns = std::collections::BTreeSet::new();
        for secret in secrets {
            collect_secret_patterns(secret.expose(), &mut patterns);
        }

        if patterns.is_empty() {
            return Self::empty();
        }

        let max_pattern_len = patterns.iter().map(Vec::len).max().unwrap_or(0);
        let pattern_list: Vec<Vec<u8>> = patterns.into_iter().collect();
        let automaton = aho_corasick::AhoCorasickBuilder::new()
            .match_kind(aho_corasick::MatchKind::LeftmostLongest)
            .build(&pattern_list)
            .ok();

        match automaton {
            Some(automaton) => Self { automaton: Some(automaton), max_pattern_len },
            None => Self::empty(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.automaton.is_none()
    }

    #[must_use]
    pub fn mask_bytes(&self, input: &[u8]) -> Vec<u8> {
        let Some(automaton) = &self.automaton else {
            return input.to_vec();
        };
        let mut output = Vec::with_capacity(input.len());
        let mut cursor = 0usize;
        for mat in automaton.find_iter(input) {
            output.extend_from_slice(&input[cursor..mat.start()]);
            output.extend_from_slice(REDACTED_BYTES);
            cursor = mat.end();
        }
        output.extend_from_slice(&input[cursor..]);
        output
    }

    #[must_use]
    pub fn mask_str(&self, input: &str) -> String {
        let masked = self.mask_bytes(input.as_bytes());
        String::from_utf8_lossy(&masked).into_owned()
    }

    #[must_use]
    pub fn new_stream(&self) -> StreamMasker<'_> {
        StreamMasker { masker: self, pending: Vec::new() }
    }
}

fn collect_secret_patterns(raw: &str, patterns: &mut std::collections::BTreeSet<Vec<u8>>) {
    if raw.is_empty() {
        return;
    }
    patterns.insert(raw.as_bytes().to_vec());

    let trimmed = raw.trim();
    if !trimmed.is_empty() {
        patterns.insert(trimmed.as_bytes().to_vec());
    }

    if raw.contains('\n') {
        for line in raw.lines() {
            let line = line.trim();
            if line.len() >= MIN_MULTILINE_LINE_LEN {
                patterns.insert(line.as_bytes().to_vec());
            }
        }
    }

    if raw.len() >= MIN_DERIVED_PATTERN_LEN {
        let encoded = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
        patterns.insert(encoded.into_bytes());
        let url_encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw.as_bytes());
        patterns.insert(url_encoded.into_bytes());
    }
    if trimmed.len() >= MIN_DERIVED_PATTERN_LEN && trimmed != raw {
        let encoded = base64::engine::general_purpose::STANDARD.encode(trimmed.as_bytes());
        patterns.insert(encoded.into_bytes());
    }
}

#[derive(Debug)]
pub struct StreamMasker<'a> {
    masker: &'a SecretMasker,
    pending: Vec<u8>,
}

impl StreamMasker<'_> {
    #[must_use]
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let Some(automaton) = &self.masker.automaton else {
            return chunk.to_vec();
        };
        if chunk.is_empty() {
            return Vec::new();
        }

        self.pending.extend_from_slice(chunk);
        let hold = self.masker.max_pattern_len.saturating_sub(1);
        if self.pending.len() <= hold {
            return Vec::new();
        }
        let safe_end = self.pending.len() - hold;

        let mut output = Vec::with_capacity(safe_end);
        let mut cursor = 0usize;
        let mut remainder_start = safe_end;

        for mat in automaton.find_iter(&self.pending) {
            if mat.start() >= safe_end {
                break;
            }
            if mat.end() <= safe_end {
                output.extend_from_slice(&self.pending[cursor..mat.start()]);
                output.extend_from_slice(REDACTED_BYTES);
                cursor = mat.end();
            } else {
                output.extend_from_slice(&self.pending[cursor..mat.start()]);
                remainder_start = mat.start();
                cursor = remainder_start;
                break;
            }
        }

        if cursor < remainder_start {
            output.extend_from_slice(&self.pending[cursor..remainder_start]);
        }

        let remaining = self.pending.split_off(remainder_start);
        self.pending = remaining;
        output
    }

    #[must_use]
    pub fn finish(&mut self) -> Vec<u8> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        let tail = std::mem::take(&mut self.pending);
        self.masker.mask_bytes(&tail)
    }
}

#[must_use]
pub fn strip_ansi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'[' => {
                    i += 1;
                    while i < bytes.len() {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7e).contains(&b) {
                            break;
                        }
                    }
                },
                b']' => {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                },
                _ => {
                    i += 1;
                },
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

#[must_use]
pub fn sanitize_check_run_summary(raw: &str, masker: &SecretMasker, max_bytes: usize) -> String {
    let masked_first = masker.mask_str(raw);
    let cleaned = strip_ansi(&masked_first);
    let masked_final = masker.mask_str(&cleaned);
    truncate_utf8_markdown(&masked_final, max_bytes)
}

#[must_use]
pub fn truncate_utf8_markdown(input: &str, max_bytes: usize) -> String {
    const NOTICE: &str = "\n...[truncated]";
    const CLOSED_FENCE_NOTICE: &str = "\n```\n...[truncated]";

    if input.len() <= max_bytes {
        return input.to_owned();
    }

    if max_bytes <= NOTICE.len() {
        let boundary = floor_char_boundary(input, max_bytes);
        return input[..boundary].to_owned();
    }

    let initial_limit = max_bytes.saturating_sub(CLOSED_FENCE_NOTICE.len());
    let boundary = floor_char_boundary(input, initial_limit);
    let prefix = &input[..boundary];
    let fence_count = prefix.lines().filter(|line| line.trim_start().starts_with("```")).count();

    let suffix = if fence_count % 2 == 1 { CLOSED_FENCE_NOTICE } else { NOTICE };
    let target_len = max_bytes.saturating_sub(suffix.len());
    let cut = floor_char_boundary(input, target_len);
    let mut result = String::with_capacity(cut + suffix.len());
    result.push_str(&input[..cut]);
    result.push_str(suffix);
    result
}

fn floor_char_boundary(input: &str, max_bytes: usize) -> usize {
    if max_bytes >= input.len() {
        return input.len();
    }
    let mut index = max_bytes;
    while index > 0 && !input.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRuntimeEnv {
    pub path: String,
    pub nix_remote: Option<String>,
    pub ssl_cert_file: Option<String>,
}

impl Default for WorkerRuntimeEnv {
    fn default() -> Self {
        Self {
            path: DEFAULT_SAFE_PATH.to_owned(),
            nix_remote: Some("daemon".to_owned()),
            ssl_cert_file: None,
        }
    }
}

impl WorkerRuntimeEnv {
    #[must_use]
    pub fn from_host_minimal() -> Self {
        #[expect(
            clippy::disallowed_methods,
            reason = "captures only PATH, NIX_REMOTE, and SSL_CERT_FILE for child env"
        )]
        let read = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());

        let path = read("PATH").unwrap_or_else(|| DEFAULT_SAFE_PATH.to_owned());
        let nix_remote = read("NIX_REMOTE").or_else(|| Some("daemon".to_owned()));
        let ssl_cert_file = read("NIX_SSL_CERT_FILE").or_else(|| read("SSL_CERT_FILE"));
        Self { path, nix_remote, ssl_cert_file }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrubbedEnv {
    vars: std::collections::BTreeMap<String, String>,
}

impl ScrubbedEnv {
    #[must_use]
    pub fn build(
        runtime: &WorkerRuntimeEnv,
        home_dir: &std::path::Path,
        tmp_dir: &std::path::Path,
        step_env: &std::collections::BTreeMap<crate::config::EnvKey, String>,
        step_secrets: &[(crate::config::SecretName, &SecretValue)],
        include_nix_vars: bool,
    ) -> Self {
        let mut vars = std::collections::BTreeMap::new();
        vars.insert("PATH".to_owned(), runtime.path.clone());
        vars.insert("HOME".to_owned(), home_dir.display().to_string());
        vars.insert("TMPDIR".to_owned(), tmp_dir.display().to_string());
        vars.insert("CI".to_owned(), "true".to_owned());
        vars.insert("GARIMPO".to_owned(), "true".to_owned());
        vars.insert("TERM".to_owned(), "dumb".to_owned());
        vars.insert("NO_COLOR".to_owned(), "1".to_owned());
        vars.insert("LC_ALL".to_owned(), "C.UTF-8".to_owned());

        if include_nix_vars {
            if let Some(nix_remote) = &runtime.nix_remote {
                vars.insert("NIX_REMOTE".to_owned(), nix_remote.clone());
            }
            if let Some(cert_file) = &runtime.ssl_cert_file {
                vars.insert("NIX_SSL_CERT_FILE".to_owned(), cert_file.clone());
                vars.insert("SSL_CERT_FILE".to_owned(), cert_file.clone());
            }
        } else if let Some(cert_file) = &runtime.ssl_cert_file {
            vars.insert("SSL_CERT_FILE".to_owned(), cert_file.clone());
        }

        for (key, value) in step_env {
            vars.insert(key.as_str().to_owned(), value.clone());
        }

        for (name, value) in step_secrets {
            vars.insert(name.as_str().to_owned(), value.expose().to_owned());
        }

        Self { vars }
    }

    pub fn apply_to_tokio_command(&self, command: &mut tokio::process::Command) {
        command.env_clear();
        for (key, value) in &self.vars {
            command.env(key, value);
        }
    }

    #[must_use]
    pub fn vars(&self) -> &std::collections::BTreeMap<String, String> {
        &self.vars
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn masks_secrets_across_arbitrary_stream_chunk_boundaries() {
        let secret_a = crate::secrets::SecretValue::new("ghp_SuperSecretToken123456");
        let secret_b = crate::secrets::SecretValue::new("ghp_SuperSecretToken123456_extended");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret_a, &secret_b]);

        let payload = format!("start {} middle {} end", secret_a.expose(), secret_b.expose());

        for chunk_size in [1usize, 2, 3, 5, 7, 13, 32, payload.len()] {
            let mut stream = masker.new_stream();
            let mut combined = Vec::new();
            for chunk in payload.as_bytes().chunks(chunk_size) {
                let emitted = stream.push(chunk);
                let emitted_str = String::from_utf8_lossy(&emitted);
                assert!(
                    !emitted_str.contains(secret_a.expose()),
                    "chunk leaked secret_a at size {chunk_size}: {emitted_str:?}"
                );
                assert!(
                    !emitted_str.contains(secret_b.expose()),
                    "chunk leaked secret_b at size {chunk_size}: {emitted_str:?}"
                );
                combined.extend_from_slice(&emitted);
            }
            combined.extend_from_slice(&stream.finish());
            let result = String::from_utf8(combined).unwrap();
            assert_eq!(result, "start [REDACTED] middle [REDACTED] end");
            assert!(!result.contains("SuperSecret"));
        }
    }

    #[test]
    fn masks_multiline_and_base64_encoded_secret_variants() {
        use base64::Engine as _;

        let pem = crate::secrets::SecretValue::new(
            "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEF\n-----END PRIVATE KEY-----",
        );
        let token = crate::secrets::SecretValue::new("attic_live_secret_987654321");
        let masker = crate::secrets::SecretMasker::from_secrets([&pem, &token]);

        let encoded = base64::engine::general_purpose::STANDARD.encode(token.as_bytes());
        let text = format!(
            "line1: MIIEvQIBADANBgkqhkiG9w0BAQEF\nbase64: {encoded}\nraw: {}",
            token.expose()
        );
        let redacted = masker.mask_str(&text);
        assert!(!redacted.contains("MIIEvQIBADANBgkqhkiG9w0BAQEF"));
        assert!(!redacted.contains(&encoded));
        assert!(!redacted.contains(token.expose()));
    }

    #[test]
    fn sanitizes_check_run_summary_with_ansi_split_secrets_and_byte_limit() {
        let secret = crate::secrets::SecretValue::new("ghs_SecretSplitByAnsiColor99");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]);

        let raw = "```log\n\x1b[31mghs_SecretSplit\x1b[0mByAnsiColor99 failed\n```\n";
        let sanitized = crate::secrets::sanitize_check_run_summary(
            raw,
            &masker,
            crate::secrets::CHECK_RUN_MAX_BYTES,
        );
        assert!(!sanitized.contains("ghs_SecretSplit"));
        assert!(!sanitized.contains("ByAnsiColor99"));
        assert!(!sanitized.contains('\x1b'));
        assert!(sanitized.contains("[REDACTED] failed"));

        let oversized = format!("```text\n{}\n```", "é".repeat(40_000));
        let truncated = crate::secrets::sanitize_check_run_summary(
            &oversized,
            &masker,
            crate::secrets::CHECK_RUN_MAX_BYTES,
        );
        assert!(truncated.len() <= crate::secrets::CHECK_RUN_MAX_BYTES);
        assert!(truncated.ends_with("\n```\n...[truncated]"));
    }

    #[test]
    fn scoped_secrets_never_resolve_for_pull_requests() {
        let secret = crate::secrets::ScopedSecret {
            name: crate::config::SecretName::parse("ATTIC_TOKEN").unwrap(),
            value: crate::secrets::SecretValue::new("attic-secret-xyz"),
            allowed_branches: vec![crate::config::BranchPattern::parse("main").unwrap()],
        };
        let pr = crate::config::RunContext::pull_request("refs/heads/main");
        assert!(!secret.is_allowed_for(&pr));

        let push_feature = crate::config::RunContext::push("refs/heads/feature");
        assert!(!secret.is_allowed_for(&push_feature));

        let push_main = crate::config::RunContext::push("refs/heads/main");
        assert!(secret.is_allowed_for(&push_main));
    }

    #[test]
    fn secret_value_debug_is_redacted() {
        let secret = crate::secrets::SecretValue::new("never-print-me");
        let formatted = format!("{secret:?}");
        assert_eq!(formatted, crate::secrets::REDACTED);
        assert!(!formatted.contains("never-print-me"));
    }
}
