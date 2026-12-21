use base64::Engine as _;
use zeroize::Zeroize as _;

pub const REDACTED: &str = "[REDACTED]";
pub const REDACTED_BYTES: &[u8] = b"[REDACTED]";
pub const CHECK_RUN_MAX_BYTES: usize = 65_535;
pub const DEFAULT_SAFE_PATH: &str = "/run/current-system/sw/bin:/usr/local/bin:/usr/bin:/bin";

const MIN_DERIVED_PATTERN_LEN: usize = 6;
const MIN_MULTILINE_LINE_LEN: usize = 4;
const DFA_PATTERN_BYTES_MAX: usize = 64 * 1024;

const _: () = assert!(CHECK_RUN_MAX_BYTES == 65_535);
const _: () = assert!(MIN_DERIVED_PATTERN_LEN >= MIN_MULTILINE_LINE_LEN);
const _: () = assert!(matches!(REDACTED.as_bytes(), [_, ..]));
const _: () = assert!(REDACTED_BYTES.len() == REDACTED.len());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMaskerError(String);

impl std::fmt::Display for SecretMaskerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "failed to initialize secret masker: {}", self.0)
    }
}

impl std::error::Error for SecretMaskerError {}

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
        if matches!(
            context.event,
            crate::config::TriggerEvent::PullRequest | crate::config::TriggerEvent::Comment
        ) {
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
    pub fn contains_name(&self, name: &str) -> bool {
        self.secrets.contains_key(name)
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

const PREFIX_BLOOM_WORDS: usize = 64;
const STREAM_COMPACT_MIN_BYTES: usize = 4096;

#[derive(Debug, Clone)]
struct PrefixFilter {
    has_short: bool,
    short_first_bytes: [bool; 256],
    has_long: bool,
    long_bloom: [u64; PREFIX_BLOOM_WORDS],
}

impl PrefixFilter {
    fn from_patterns(patterns: &[Vec<u8>]) -> Self {
        let mut has_short = false;
        let mut short_first_bytes = [false; 256];
        let mut has_long = false;
        let mut long_bloom = [0_u64; PREFIX_BLOOM_WORDS];
        for pattern in patterns {
            if let Some(&prefix) = pattern.first_chunk::<4>() {
                has_long = true;
                let (word, bit) = Self::long_bit(prefix);
                long_bloom[word] |= bit;
            } else if let Some(&first) = pattern.first() {
                has_short = true;
                short_first_bytes[usize::from(first)] = true;
            }
        }
        Self { has_short, short_first_bytes, has_long, long_bloom }
    }

    fn long_bit(prefix: [u8; 4]) -> (usize, u64) {
        let hash = u32::from_ne_bytes(prefix).wrapping_mul(0x9e37_79b1) >> 20;
        let index = usize::try_from(hash).unwrap_or(0);
        let word = index >> 6;
        assert!(word < PREFIX_BLOOM_WORDS);
        (word, 1_u64 << (index & 63))
    }

    fn matches_short(&self, byte: u8) -> bool {
        self.short_first_bytes[usize::from(byte)]
    }

    fn matches_long(&self, prefix: [u8; 4]) -> bool {
        let (word, bit) = Self::long_bit(prefix);
        (self.long_bloom[word] & bit) != 0
    }
}

#[derive(Debug, Clone)]
enum MaskerEngine {
    Empty,
    Active {
        automaton: aho_corasick::AhoCorasick,
        max_pattern_len: std::num::NonZeroUsize,
        prefix_filter: Box<PrefixFilter>,
    },
}

#[derive(Debug, Clone)]
pub struct SecretMasker {
    engine: MaskerEngine,
}

impl SecretMasker {
    #[must_use]
    pub fn empty() -> Self {
        Self { engine: MaskerEngine::Empty }
    }

    pub fn from_secrets<'a, I>(secrets: I) -> Result<Self, SecretMaskerError>
    where
        I: IntoIterator<Item = &'a SecretValue>,
    {
        let mut patterns = std::collections::BTreeSet::new();
        for secret in secrets {
            collect_secret_patterns(secret.expose(), &mut patterns);
        }

        if patterns.is_empty() {
            return Ok(Self::empty());
        }

        let max_len =
            patterns.iter().map(Vec::len).max().and_then(std::num::NonZeroUsize::new).ok_or_else(
                || SecretMaskerError("non-empty secret set had zero length".to_owned()),
            )?;
        let pattern_list: Vec<Vec<u8>> = patterns.into_iter().collect();
        let prefix_filter = PrefixFilter::from_patterns(&pattern_list);
        let pattern_bytes: usize = pattern_list.iter().map(Vec::len).sum();
        let kind = if pattern_bytes <= DFA_PATTERN_BYTES_MAX {
            aho_corasick::AhoCorasickKind::DFA
        } else {
            aho_corasick::AhoCorasickKind::ContiguousNFA
        };
        let automaton = aho_corasick::AhoCorasickBuilder::new()
            .match_kind(aho_corasick::MatchKind::LeftmostLongest)
            .kind(Some(kind))
            .build(&pattern_list)
            .or_else(|_| {
                aho_corasick::AhoCorasickBuilder::new()
                    .match_kind(aho_corasick::MatchKind::LeftmostLongest)
                    .build(&pattern_list)
            })
            .map_err(|error| SecretMaskerError(error.to_string()))?;

        Ok(Self {
            engine: MaskerEngine::Active {
                automaton,
                max_pattern_len: max_len,
                prefix_filter: Box::new(prefix_filter),
            },
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self.engine, MaskerEngine::Empty)
    }

    #[must_use]
    pub fn mask_bytes(&self, input: &[u8]) -> Vec<u8> {
        self.mask_tracking(input, |_, _| {})
    }

    fn mask_tracking(&self, input: &[u8], mut replaced: impl FnMut(usize, usize)) -> Vec<u8> {
        let MaskerEngine::Active { automaton, .. } = &self.engine else {
            return input.to_vec();
        };
        let mut output = Vec::with_capacity(input.len());
        let mut cursor = 0usize;
        for mat in automaton.find_iter(input) {
            assert!(mat.start() >= cursor);
            assert!(mat.end() <= input.len());
            output.extend_from_slice(&input[cursor..mat.start()]);
            replaced(output.len(), mat.len());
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
        StreamMasker {
            masker: self,
            pending: Vec::new(),
            head: 0,
            short_candidates: std::collections::VecDeque::new(),
            long_candidates: std::collections::VecDeque::new(),
        }
    }
}

fn collect_encoded_variants(value: &str, patterns: &mut std::collections::BTreeSet<Vec<u8>>) {
    if value.len() < MIN_DERIVED_PATTERN_LEN {
        return;
    }
    let bytes = value.as_bytes();
    patterns.insert(base64::engine::general_purpose::STANDARD.encode(bytes).into_bytes());
    patterns.insert(base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes).into_bytes());
    patterns.insert(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes).into_bytes());
}

fn collect_xml_escaped(value: &str, patterns: &mut std::collections::BTreeSet<Vec<u8>>) {
    let text = value.replace('&', "&amp;").replace('<', "&lt;");
    let text_gt = text.replace('>', "&gt;");
    let attribute = text_gt.replace('"', "&quot;");
    let every = attribute.replace('\'', "&apos;");
    let numeric = text_gt.replace('"', "&#34;").replace('\'', "&#39;");
    patterns.extend([text, text_gt, attribute, every, numeric].map(String::into_bytes));
}

fn collect_secret_patterns(raw: &str, patterns: &mut std::collections::BTreeSet<Vec<u8>>) {
    if raw.is_empty() {
        return;
    }
    patterns.insert(raw.as_bytes().to_vec());

    let trimmed = raw.trim();
    if !trimmed.is_empty() {
        patterns.insert(trimmed.as_bytes().to_vec());
        collect_xml_escaped(trimmed, patterns);
    }

    if raw.contains('\n') {
        for line in raw.lines() {
            let line = line.trim();
            if line.len() >= MIN_MULTILINE_LINE_LEN {
                patterns.insert(line.as_bytes().to_vec());
                collect_xml_escaped(line, patterns);
            }
        }
    }

    collect_encoded_variants(raw, patterns);
    if trimmed != raw {
        collect_encoded_variants(trimmed, patterns);
    }
}

#[derive(Debug)]
pub struct StreamMasker<'a> {
    masker: &'a SecretMasker,
    pending: Vec<u8>,
    head: usize,
    short_candidates: std::collections::VecDeque<usize>,
    long_candidates: std::collections::VecDeque<usize>,
}

impl Drop for StreamMasker<'_> {
    fn drop(&mut self) {
        self.pending.zeroize();
    }
}

impl StreamMasker<'_> {
    fn record_candidates(&mut self, prefix_filter: &PrefixFilter, old_len: usize) {
        if prefix_filter.has_short {
            for pos in old_len..self.pending.len() {
                if prefix_filter.matches_short(self.pending[pos]) {
                    self.short_candidates.push_back(pos);
                }
            }
        }
        if prefix_filter.has_long && self.pending.len() >= 4 {
            let start = old_len.saturating_sub(3).max(self.head);
            let last = self.pending.len() - 4;
            if start <= last {
                for pos in start..=last {
                    let prefix = [
                        self.pending[pos],
                        self.pending[pos + 1],
                        self.pending[pos + 2],
                        self.pending[pos + 3],
                    ];
                    if prefix_filter.matches_long(prefix) {
                        self.long_candidates.push_back(pos);
                    }
                }
            }
        }
    }

    fn discard_candidates_before(&mut self, offset: usize) {
        while self.short_candidates.front().is_some_and(|&pos| pos < offset) {
            self.short_candidates.pop_front();
        }
        while self.long_candidates.front().is_some_and(|&pos| pos < offset) {
            self.long_candidates.pop_front();
        }
    }

    fn next_candidate(&self) -> Option<usize> {
        match (self.short_candidates.front().copied(), self.long_candidates.front().copied()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn compact_if_needed(&mut self, hold: usize) {
        let threshold = hold.max(STREAM_COMPACT_MIN_BYTES);
        if self.head < threshold || self.head.saturating_mul(2) < self.pending.len() {
            return;
        }
        let shift = self.head;
        let remaining = self.pending.len() - shift;
        self.pending.copy_within(shift.., 0);
        self.pending[remaining..].zeroize();
        self.pending.truncate(remaining);
        for pos in &mut self.short_candidates {
            *pos -= shift;
        }
        for pos in &mut self.long_candidates {
            *pos -= shift;
        }
        self.head = 0;
    }

    #[must_use]
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.push_tracking(chunk, |_, _| {})
    }

    pub(crate) fn push_tracking(
        &mut self,
        chunk: &[u8],
        mut replaced: impl FnMut(usize, usize),
    ) -> Vec<u8> {
        let MaskerEngine::Active { automaton, max_pattern_len, prefix_filter } =
            &self.masker.engine
        else {
            return chunk.to_vec();
        };
        if chunk.is_empty() {
            return Vec::new();
        }

        let old_len = self.pending.len();
        self.pending.extend_from_slice(chunk);
        self.record_candidates(prefix_filter, old_len);

        let hold = max_pattern_len.get().saturating_sub(1);
        let available = self.pending.len() - self.head;
        if available <= hold {
            return Vec::new();
        }
        let safe_end = self.pending.len() - hold;
        assert!(safe_end > self.head);
        assert!(safe_end <= self.pending.len());

        self.discard_candidates_before(self.head);
        let Some(first_candidate) = self.next_candidate().filter(|&pos| pos < safe_end) else {
            let output = self.pending[self.head..safe_end].to_vec();
            self.head = safe_end;
            self.discard_candidates_before(self.head);
            self.compact_if_needed(hold);
            return output;
        };

        assert!(first_candidate >= self.head);
        let mut output = Vec::with_capacity(safe_end - self.head);
        output.extend_from_slice(&self.pending[self.head..first_candidate]);
        let mut cursor = first_candidate;
        let mut remainder_start = safe_end;

        for mat in automaton.find_iter(&self.pending[first_candidate..]) {
            let abs_start = first_candidate + mat.start();
            let abs_end = first_candidate + mat.end();
            if abs_start >= safe_end {
                break;
            }
            if abs_end <= safe_end {
                output.extend_from_slice(&self.pending[cursor..abs_start]);
                replaced(output.len(), mat.len());
                output.extend_from_slice(REDACTED_BYTES);
                cursor = abs_end;
            } else {
                output.extend_from_slice(&self.pending[cursor..abs_start]);
                remainder_start = abs_start;
                cursor = remainder_start;
                break;
            }
        }

        assert!(cursor <= remainder_start);
        assert!(remainder_start <= self.pending.len());

        if cursor < remainder_start {
            output.extend_from_slice(&self.pending[cursor..remainder_start]);
        }

        self.head = remainder_start;
        self.discard_candidates_before(self.head);
        self.compact_if_needed(hold);
        output
    }

    #[must_use]
    pub fn finish(&mut self) -> Vec<u8> {
        self.finish_tracking(|_, _| {})
    }

    pub(crate) fn finish_tracking(&mut self, replaced: impl FnMut(usize, usize)) -> Vec<u8> {
        if self.head >= self.pending.len() {
            self.pending.zeroize();
            self.pending.clear();
            self.head = 0;
            self.short_candidates.clear();
            self.long_candidates.clear();
            return Vec::new();
        }
        let masked = self.masker.mask_tracking(&self.pending[self.head..], replaced);
        self.pending.zeroize();
        self.pending.clear();
        self.head = 0;
        self.short_candidates.clear();
        self.long_candidates.clear();
        masked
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
pub fn markdown_fence_for(content: &str) -> String {
    let mut max_run = 0usize;
    let mut current_run = 0usize;
    for byte in content.bytes() {
        if byte == b'`' {
            current_run += 1;
            if current_run > max_run {
                max_run = current_run;
            }
        } else {
            current_run = 0;
        }
    }
    "`".repeat(max_run.max(2) + 1)
}

#[must_use]
pub(crate) fn finalize_check_run_summary(
    mut summary: String,
    failure_logs: Option<&str>,
    masker: &SecretMasker,
) -> String {
    if let Some(tail_text) = failure_logs {
        let masked_first = masker.mask_str(tail_text);
        let cleaned = strip_ansi(&masked_first);
        let sanitized_tail = masker.mask_str(&cleaned);
        if !sanitized_tail.trim().is_empty() {
            let fence = markdown_fence_for(&sanitized_tail);
            assert!(fence.len() >= 3, "markdown fence must be at least three backticks");
            summary.push_str("\n#### Failure Logs\n\n");
            summary.push_str(&fence);
            summary.push_str("text\n");
            summary.push_str(&sanitized_tail);
            if !summary.ends_with('\n') {
                summary.push('\n');
            }
            summary.push_str(&fence);
            summary.push('\n');
        }
    }
    let result = sanitize_check_run_summary(&summary, masker, CHECK_RUN_MAX_BYTES);
    assert!(result.len() <= CHECK_RUN_MAX_BYTES);
    result
}

#[must_use]
pub fn truncate_utf8_markdown(input: &str, max_bytes: usize) -> String {
    const NOTICE: &str = "\n...[truncated]";

    if input.len() <= max_bytes {
        return input.to_owned();
    }

    if max_bytes <= NOTICE.len() {
        let boundary = floor_char_boundary(input, max_bytes);
        let truncated = input[..boundary].to_owned();
        assert!(truncated.len() <= max_bytes);
        return truncated;
    }

    let cut_plain = floor_char_boundary(input, max_bytes - NOTICE.len());
    let Some(open_fence_len) = unclosed_backtick_fence(&input[..cut_plain]) else {
        let mut result = String::with_capacity(cut_plain + NOTICE.len());
        result.push_str(&input[..cut_plain]);
        result.push_str(NOTICE);
        assert!(result.len() <= max_bytes);
        return result;
    };

    let close_overhead = 1 + open_fence_len + NOTICE.len();
    if max_bytes <= close_overhead {
        let boundary = floor_char_boundary(input, max_bytes);
        let truncated = input[..boundary].to_owned();
        assert!(truncated.len() <= max_bytes);
        return truncated;
    }

    let cut_closed = floor_char_boundary(input, max_bytes - close_overhead);
    let mut result = String::with_capacity(max_bytes);
    result.push_str(&input[..cut_closed]);
    if let Some(remaining_fence_len) = unclosed_backtick_fence(&input[..cut_closed])
        && remaining_fence_len <= open_fence_len
    {
        result.push('\n');
        for _ in 0..remaining_fence_len {
            result.push('`');
        }
    }
    result.push_str(NOTICE);
    assert!(result.len() <= max_bytes);
    result
}

fn unclosed_backtick_fence(text: &str) -> Option<usize> {
    let mut active_fence: Option<usize> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let leading_ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
        if leading_ticks < 3 {
            continue;
        }
        match active_fence {
            None => {
                active_fence = Some(leading_ticks);
            },
            Some(open_len) => {
                if leading_ticks >= open_len && trimmed[leading_ticks..].trim().is_empty() {
                    active_fence = None;
                }
            },
        }
    }
    active_fence
}

pub(crate) fn floor_char_boundary(input: &str, max_bytes: usize) -> usize {
    if max_bytes >= input.len() {
        return input.len();
    }
    let mut index = max_bytes;
    while index > 0 && !input.is_char_boundary(index) {
        index -= 1;
    }
    assert!(input.is_char_boundary(index));
    assert!(index <= max_bytes);
    index
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRuntimeEnv {
    pub path: String,
    pub nix_remote: Option<String>,
    pub nix_config: Option<String>,
    pub ssl_cert_file: Option<String>,
    pub xdg_cache_home: Option<String>,
}

impl Default for WorkerRuntimeEnv {
    fn default() -> Self {
        Self {
            path: DEFAULT_SAFE_PATH.to_owned(),
            nix_remote: Some("daemon".to_owned()),
            nix_config: None,
            ssl_cert_file: None,
            xdg_cache_home: None,
        }
    }
}

fn is_writable_dir(dir: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(dir) else {
        return false;
    };
    if !meta.is_dir() || meta.permissions().readonly() {
        return false;
    }
    #[cfg(unix)]
    {
        rustix::fs::accessat(
            rustix::fs::CWD,
            dir,
            rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
            rustix::fs::AtFlags::EACCESS,
        )
        .is_ok()
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn is_usable_home_dir(path: &str) -> bool {
    let dir = std::path::Path::new(path);
    if !dir.is_absolute() {
        return false;
    }
    let cache_dir = dir.join(".cache");
    match std::fs::symlink_metadata(&cache_dir) {
        Ok(_) => is_writable_dir(&cache_dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => is_writable_dir(dir),
        Err(_) => false,
    }
}

fn resolve_xdg_cache_home(
    xdg_cache_home: Option<String>,
    worker_state_dir: Option<String>,
    home: Option<String>,
) -> Option<String> {
    let resolved = xdg_cache_home
        .filter(|path| std::path::Path::new(path).is_absolute())
        .or_else(|| {
            worker_state_dir.filter(|path| std::path::Path::new(path).is_absolute()).map(
                |state_dir| {
                    std::path::PathBuf::from(state_dir)
                        .join(crate::agent::CACHE_DIR)
                        .display()
                        .to_string()
                },
            )
        })
        .or_else(|| {
            home.filter(|path| std::path::Path::new(path).is_absolute())
                .map(|home| std::path::PathBuf::from(home).join(".cache").display().to_string())
        });
    if let Some(path) = &resolved {
        assert!(
            std::path::Path::new(path).is_absolute(),
            "resolved XDG_CACHE_HOME must be absolute"
        );
    }
    resolved
}

impl WorkerRuntimeEnv {
    #[must_use]
    pub fn from_host_minimal() -> Self {
        #[expect(
            clippy::disallowed_methods,
            reason = "captures PATH, NIX_REMOTE, SSL_CERT_FILE, and XDG_CACHE_HOME for child env"
        )]
        let read = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());

        let path = read("PATH").unwrap_or_else(|| DEFAULT_SAFE_PATH.to_owned());
        let nix_remote = read("NIX_REMOTE").or_else(|| Some("daemon".to_owned()));
        let ssl_cert_file = read("NIX_SSL_CERT_FILE").or_else(|| read("SSL_CERT_FILE"));
        let xdg_cache_home = resolve_xdg_cache_home(
            read("XDG_CACHE_HOME"),
            read("GARIMPO_WORKER_STATE_DIR"),
            read("HOME").filter(|home| is_usable_home_dir(home)),
        );
        Self { path, nix_remote, ssl_cert_file, xdg_cache_home, nix_config: None }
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
        vars.insert("TERM".to_owned(), "dumb".to_owned());
        vars.insert("NO_COLOR".to_owned(), "1".to_owned());
        vars.insert("LC_ALL".to_owned(), "C.UTF-8".to_owned());

        for (key, value) in step_env {
            assert!(!crate::config::is_reserved_env_key(key.as_str()));
            vars.insert(key.as_str().to_owned(), value.clone());
        }

        for (name, value) in step_secrets {
            assert!(!crate::config::is_reserved_env_key(name.as_str()));
            assert!(!step_env.keys().any(|env_key| env_key.as_str() == name.as_str()));
            vars.insert(name.as_str().to_owned(), value.expose().to_owned());
        }

        vars.insert("PATH".to_owned(), runtime.path.clone());
        vars.insert("HOME".to_owned(), home_dir.display().to_string());
        vars.insert("TMPDIR".to_owned(), tmp_dir.display().to_string());
        vars.insert("CI".to_owned(), "true".to_owned());
        vars.insert("GARIMPO".to_owned(), "true".to_owned());

        if include_nix_vars {
            if let Some(config) = &runtime.nix_config {
                vars.insert("NIX_CONFIG".to_owned(), config.clone());
            }
            if let Some(nix_remote) = &runtime.nix_remote {
                vars.insert("NIX_REMOTE".to_owned(), nix_remote.clone());
            }
            if let Some(xdg_cache_home) = &runtime.xdg_cache_home {
                vars.insert("XDG_CACHE_HOME".to_owned(), xdg_cache_home.clone());
            }
            if let Some(cert_file) = &runtime.ssl_cert_file {
                vars.insert("NIX_SSL_CERT_FILE".to_owned(), cert_file.clone());
                vars.insert("SSL_CERT_FILE".to_owned(), cert_file.clone());
            }
        } else if let Some(cert_file) = &runtime.ssl_cert_file {
            vars.insert("SSL_CERT_FILE".to_owned(), cert_file.clone());
        }

        Self { vars }
    }

    pub(crate) fn set_worker_var(&mut self, key: &'static str, value: String) {
        self.vars.insert(key.to_owned(), value);
    }

    pub(crate) fn insert_dispatch_inputs(
        &mut self,
        inputs: &std::collections::BTreeMap<String, String>,
        protected_keys: &std::collections::BTreeSet<String>,
    ) {
        assert!(inputs.len() <= project_config::DISPATCH_INPUTS_MAX);
        for (name, value) in inputs {
            if !project_config::is_valid_dispatch_input_name(name) || value.contains('\0') {
                continue;
            }
            let env_key = project_config::dispatch_input_env_key(name);
            if crate::config::is_reserved_env_key(&env_key) || protected_keys.contains(&env_key) {
                continue;
            }
            assert!(!protected_keys.contains(&env_key));
            self.vars.insert(env_key, value.clone());
        }
    }

    pub fn apply_to_tokio_command(&self, command: &mut tokio::process::Command) {
        command.env_clear();
        for (key, value) in &self.vars {
            command.env(key, value);
        }
    }

    #[must_use]
    pub(crate) fn into_vars(self) -> Vec<(String, String)> {
        self.vars.into_iter().collect()
    }

    #[must_use]
    pub fn vars(&self) -> &std::collections::BTreeMap<String, String> {
        &self.vars
    }
}

pub struct GitCloneAuth {
    config_key: String,
    encoded_auth: zeroize::Zeroizing<String>,
    header_value: zeroize::Zeroizing<String>,
    token: SecretValue,
}

impl std::fmt::Debug for GitCloneAuth {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GitCloneAuth")
            .field("config_key", &self.config_key)
            .field("header_value", &REDACTED)
            .finish_non_exhaustive()
    }
}

impl GitCloneAuth {
    pub fn for_github_token(git_base_url: &str, token: SecretValue) -> Result<Self, &'static str> {
        let base = git_base_url.trim_end_matches('/');
        let Some(rest) = base.strip_prefix("https://").or_else(|| base.strip_prefix("http://"))
        else {
            return Err("git_base_url must start with https:// or http://");
        };
        if rest.is_empty()
            || !rest.bytes().all(|byte| byte.is_ascii_graphic())
            || rest.contains(['?', '#', '@'])
        {
            return Err("git_base_url must have a valid ASCII host without query or userinfo");
        }
        if token.is_empty()
            || token.expose().chars().any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return Err("clone token must be non-empty without whitespace or control characters");
        }
        let raw_pair = zeroize::Zeroizing::new(format!("x-access-token:{}", token.expose()));
        let encoded_auth = zeroize::Zeroizing::new(
            base64::engine::general_purpose::STANDARD.encode(raw_pair.as_bytes()),
        );
        let header_value =
            zeroize::Zeroizing::new(format!("AUTHORIZATION: basic {}", encoded_auth.as_str()));
        let config_key = format!("http.{base}/.extraheader");
        Ok(Self { config_key, encoded_auth, header_value, token })
    }

    pub fn apply_to_git_command(&self, command: &mut tokio::process::Command) {
        command.envs(self.git_env());
    }

    #[must_use]
    pub fn git_env(&self) -> [(&'static str, &str); 4] {
        [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", &self.config_key),
            ("GIT_CONFIG_VALUE_0", self.header_value.as_str()),
        ]
    }

    #[must_use]
    pub const fn token_secret(&self) -> &SecretValue {
        &self.token
    }

    #[must_use]
    pub fn mask_secrets(&self) -> [SecretValue; 2] {
        [self.token.clone(), SecretValue::new(self.encoded_auth.as_str())]
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn masks_secrets_across_arbitrary_stream_chunk_boundaries() {
        let secret_a = crate::secrets::SecretValue::new("ghp_SuperSecretToken123456");
        let secret_b = crate::secrets::SecretValue::new("ghp_SuperSecretToken123456_extended");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret_a, &secret_b]).unwrap();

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
        let token = crate::secrets::SecretValue::new("build_live_secret_987654321");
        let masker = crate::secrets::SecretMasker::from_secrets([&pem, &token]).unwrap();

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
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();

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
            name: crate::config::SecretName::parse("BUILD_TOKEN").unwrap(),
            value: crate::secrets::SecretValue::new("build-secret-xyz"),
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

    #[test]
    fn truncate_utf8_markdown_preserves_bound_and_balances_fences_at_every_limit() {
        let input =
            "header\n```text\nline1\nline2\n```\nfooter\n```log\ninside_fence_body_data\n```";
        for max_bytes in 0..=input.len() + 4 {
            let truncated = crate::secrets::truncate_utf8_markdown(input, max_bytes);
            assert!(
                truncated.len() <= max_bytes,
                "exceeded max_bytes={max_bytes}: len={}",
                truncated.len()
            );
            if max_bytes >= 32 {
                assert!(
                    crate::secrets::unclosed_backtick_fence(&truncated).is_none(),
                    "left unclosed fence at max_bytes={max_bytes}: {truncated:?}"
                );
            }
        }

        let tricky = "0123456789\n```\nabcdefghijklmnopqrstuvwxyz";
        let truncated = crate::secrets::truncate_utf8_markdown(tricky, 30);
        assert!(truncated.len() <= 30);
        assert!(crate::secrets::unclosed_backtick_fence(&truncated).is_none());

        assert_eq!(crate::secrets::markdown_fence_for("no ticks"), "```");
        assert_eq!(crate::secrets::markdown_fence_for("has ``` inside"), "````");
    }

    #[test]
    fn git_clone_auth_encodes_extraheader_without_leaking_in_debug_or_logs() {
        let token = crate::secrets::SecretValue::new("ghs_ShortLivedCloneToken0123456789");
        let auth =
            crate::secrets::GitCloneAuth::for_github_token("https://github.com/", token).unwrap();
        let debug = format!("{auth:?}");
        assert!(!debug.contains("ghs_ShortLivedCloneToken0123456789"), "{debug}");
        assert!(debug.contains(crate::secrets::REDACTED), "{debug}");

        let mut command = tokio::process::Command::new("git");
        auth.apply_to_git_command(&mut command);
        let envs: std::collections::BTreeMap<String, String> = command
            .as_std()
            .get_envs()
            .filter_map(|(k, v)| {
                Some((k.to_str()?.to_owned(), v.and_then(std::ffi::OsStr::to_str)?.to_owned()))
            })
            .collect();
        assert_eq!(envs.get("GIT_TERMINAL_PROMPT").map(String::as_str), Some("0"));
        assert_eq!(envs.get("GIT_CONFIG_COUNT").map(String::as_str), Some("1"));
        assert_eq!(
            envs.get("GIT_CONFIG_KEY_0").map(String::as_str),
            Some("http.https://github.com/.extraheader")
        );
        let header = envs.get("GIT_CONFIG_VALUE_0").unwrap();
        assert!(header.starts_with("AUTHORIZATION: basic "));
        assert!(!header.contains("ghs_ShortLivedCloneToken0123456789"));

        let secrets = auth.mask_secrets();
        let masker = crate::secrets::SecretMasker::from_secrets(secrets.iter()).unwrap();
        let mixed_case = header.replacen("AUTHORIZATION: basic ", "Authorization: Basic ", 1);
        let leaked =
            format!("fatal: {header} and {mixed_case} and ghs_ShortLivedCloneToken0123456789");
        let scrubbed = masker.mask_str(&leaked);
        assert!(!scrubbed.contains("ghs_ShortLivedCloneToken0123456789"));
        assert!(!scrubbed.contains(header));
        assert!(!scrubbed.contains(&mixed_case));

        assert!(
            crate::secrets::GitCloneAuth::for_github_token(
                "https://github.com",
                crate::secrets::SecretValue::new("bad\ntoken"),
            )
            .is_err()
        );
        assert!(
            crate::secrets::GitCloneAuth::for_github_token(
                "https://",
                crate::secrets::SecretValue::new("ghs_validtoken"),
            )
            .is_err()
        );
        assert!(
            crate::secrets::GitCloneAuth::for_github_token(
                "https://github.com\n[core]",
                crate::secrets::SecretValue::new("ghs_validtoken"),
            )
            .is_err()
        );
    }

    #[test]
    fn finalize_check_run_summary_conditionally_appends_fenced_masked_failure_logs() {
        let secret = crate::secrets::SecretValue::new("ghs_FailureLogSecret12345");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();

        let excluded =
            crate::secrets::finalize_check_run_summary("### `build`\n".to_owned(), None, &masker);
        assert_eq!(excluded, "### `build`\n");

        let blank_tail = crate::secrets::finalize_check_run_summary(
            "### `build`\n".to_owned(),
            Some("   \n\t "),
            &masker,
        );
        assert_eq!(blank_tail, "### `build`\n");

        let ansi_only = crate::secrets::finalize_check_run_summary(
            "### `build`\n".to_owned(),
            Some("\x1b[31m   \x1b[0m\n"),
            &masker,
        );
        assert_eq!(ansi_only, "### `build`\n");

        let included = crate::secrets::finalize_check_run_summary(
            "### `build`\n".to_owned(),
            Some("has ``` ticks and ghs_FailureLogSecret12345"),
            &masker,
        );
        assert_eq!(
            included,
            "### `build`\n\n#### Failure Logs\n\n````text\n\
             has ``` ticks and [REDACTED]\n````\n"
        );

        let ansi_split_fence = crate::secrets::finalize_check_run_summary(
            "### `build`\n".to_owned(),
            Some("before\n``\x1b[0m`\n# Injected Heading"),
            &masker,
        );
        assert_eq!(
            ansi_split_fence,
            "### `build`\n\n#### Failure Logs\n\n````text\n\
             before\n```\n# Injected Heading\n````\n"
        );
        assert!(crate::secrets::unclosed_backtick_fence(&ansi_split_fence).is_none());
    }

    #[test]
    fn streams_large_payload_with_short_and_multiline_secrets_identically_to_mask_bytes() {
        let short = crate::secrets::SecretValue::new("x9z");
        let multiline = crate::secrets::SecretValue::new(format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",
            "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC".repeat(60)
        ));
        let token = crate::secrets::SecretValue::new("ghp_StreamingCompactionSecret_987654321");
        let masker =
            crate::secrets::SecretMasker::from_secrets([&short, &multiline, &token]).unwrap();

        let filler = "Compiling serde_json v1.0.154 (/build/source)\n";
        let mut payload = String::new();
        for i in 0..400 {
            payload.push_str(filler);
            if i == 100 {
                payload.push_str("short=");
                payload.push_str(short.expose());
                payload.push('\n');
            }
            if i == 200 {
                payload.push_str("token=");
                payload.push_str(token.expose());
                payload.push('\n');
            }
            if i == 300 {
                payload.push_str(multiline.expose());
                payload.push('\n');
            }
        }

        let expected = masker.mask_bytes(payload.as_bytes());
        for chunk_size in [1usize, 7, 37, 97, 4096] {
            let mut stream = masker.new_stream();
            let mut combined = Vec::with_capacity(expected.len());
            for chunk in payload.as_bytes().chunks(chunk_size) {
                combined.extend_from_slice(&stream.push(chunk));
            }
            combined.extend_from_slice(&stream.finish());
            assert_eq!(combined, expected, "mismatch for chunk_size={chunk_size}");
        }
    }

    #[test]
    fn scrubbed_env_forwards_xdg_cache_home_for_nix_invocations() {
        let runtime = crate::secrets::WorkerRuntimeEnv {
            xdg_cache_home: Some("/var/lib/garimpo-worker/cache".to_owned()),
            ..crate::secrets::WorkerRuntimeEnv::default()
        };
        let with_nix = crate::secrets::ScrubbedEnv::build(
            &runtime,
            std::path::Path::new("/tmp/home"),
            std::path::Path::new("/tmp/tmp"),
            &std::collections::BTreeMap::new(),
            &[],
            true,
        );
        assert_eq!(
            with_nix.vars().get("XDG_CACHE_HOME").map(String::as_str),
            Some("/var/lib/garimpo-worker/cache")
        );
        let without_nix = crate::secrets::ScrubbedEnv::build(
            &runtime,
            std::path::Path::new("/tmp/home"),
            std::path::Path::new("/tmp/tmp"),
            &std::collections::BTreeMap::new(),
            &[],
            false,
        );
        assert!(!without_nix.vars().contains_key("XDG_CACHE_HOME"));
    }

    #[test]
    fn resolve_xdg_cache_home_prefers_explicit_then_state_dir_then_home() {
        assert_eq!(
            crate::secrets::resolve_xdg_cache_home(
                Some("/explicit/cache".to_owned()),
                Some("/var/lib/garimpo-worker".to_owned()),
                Some("/home/user".to_owned()),
            ),
            Some("/explicit/cache".to_owned()),
        );
        assert_eq!(
            crate::secrets::resolve_xdg_cache_home(
                None,
                Some("/var/lib/garimpo-worker".to_owned()),
                Some("/var/empty".to_owned()),
            ),
            Some("/var/lib/garimpo-worker/cache".to_owned()),
        );
        assert_eq!(
            crate::secrets::resolve_xdg_cache_home(None, None, Some("/home/user".to_owned())),
            Some("/home/user/.cache".to_owned()),
        );
        assert_eq!(
            crate::secrets::resolve_xdg_cache_home(
                Some("relative/cache".to_owned()),
                Some("relative/state".to_owned()),
                Some("relative/home".to_owned()),
            ),
            None,
        );
        assert_eq!(crate::secrets::resolve_xdg_cache_home(None, None, None), None);
    }

    #[cfg(unix)]
    #[test]
    fn usable_home_dir_rejects_missing_and_readonly_directories() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = std::env::temp_dir().join(format!("garimpo-home-{}", uuid::Uuid::new_v4()));
        let writable = root.join("writable");
        let readonly = root.join("readonly");
        let readonly_cache = root.join("readonly-cache");
        let file_cache = root.join("file-cache");
        let missing = root.join("homeless-shelter");
        std::fs::create_dir_all(&writable).unwrap();
        std::fs::create_dir_all(&readonly).unwrap();
        std::fs::create_dir_all(readonly_cache.join(".cache")).unwrap();
        std::fs::create_dir_all(&file_cache).unwrap();
        std::fs::write(file_cache.join(".cache"), b"not a dir").unwrap();
        std::fs::set_permissions(&readonly, std::fs::Permissions::from_mode(0o555)).unwrap();
        std::fs::set_permissions(
            readonly_cache.join(".cache"),
            std::fs::Permissions::from_mode(0o555),
        )
        .unwrap();

        assert!(crate::secrets::is_usable_home_dir(&writable.display().to_string()));
        assert!(!crate::secrets::is_usable_home_dir(&readonly.display().to_string()));
        assert!(!crate::secrets::is_usable_home_dir(&readonly_cache.display().to_string()));
        assert!(!crate::secrets::is_usable_home_dir(&file_cache.display().to_string()));
        assert!(!crate::secrets::is_usable_home_dir(&missing.display().to_string()));
        assert!(!crate::secrets::is_usable_home_dir("relative/home"));
        if !rustix::process::geteuid().is_root() {
            assert!(!crate::secrets::is_usable_home_dir("/"));
        }

        std::fs::set_permissions(&readonly, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(
            readonly_cache.join(".cache"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn masks_xml_escaped_lines_of_a_multiline_secret() {
        let secret = crate::secrets::SecretValue::new(
            "{\n  \"id\": \"fake&<key>'01\",\n  \"token\": \"fake-token-02\"\n}",
        );
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        for escaped in [
            r#""id": "fake&amp;&lt;key>'01","#,
            r#""id": "fake&amp;&lt;key&gt;'01","#,
            "&quot;id&quot;: &quot;fake&amp;&lt;key&gt;'01&quot;,",
            "&quot;id&quot;: &quot;fake&amp;&lt;key&gt;&apos;01&quot;,",
            "&#34;id&#34;: &#34;fake&amp;&lt;key&gt;&#39;01&#34;,",
            "&quot;token&quot;: &quot;fake-token-02&quot;",
        ] {
            let report = format!("<failure>got {escaped} here</failure>");
            assert_eq!(masker.mask_str(&report), "<failure>got [REDACTED] here</failure>");
        }
    }

    #[test]
    fn masks_the_largest_secret_in_bounded_memory() {
        let mut value = String::new();
        for index in 0_u32.. {
            let line = format!("{index}: \"k<&>\" 'abcdefghijklmnopqrstuvwxyz'\n");
            if value.len() + line.len() > 65_536 {
                break;
            }
            value.push_str(&line);
        }
        let secret = crate::secrets::SecretValue::new(value);
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let crate::secrets::MaskerEngine::Active { automaton, .. } = &masker.engine else {
            unreachable!("the secret is not empty");
        };
        assert!(automaton.memory_usage() < 64 * 1024 * 1024, "{}", automaton.memory_usage());
        let log = format!("before {} after", secret.expose());
        assert_eq!(masker.mask_str(&log), "before [REDACTED] after");
    }
}
