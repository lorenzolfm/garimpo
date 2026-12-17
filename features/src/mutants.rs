use sha2::Digest as _;

pub const CLUSTER_SAMPLE_DIFFS_MAX: usize = 3;
pub const CLUSTER_SAMPLE_DIFF_BYTES_MAX: usize = 2_048;
pub const PRIORITY_PREFIXES_MAX: usize = project_config::PRIORITY_PATH_PREFIXES_MAX;

const PRIORITY_TIER_CONFIGURED_BASE: u32 = 40;
const PRIORITY_TIER_SECURITY_BASE: u32 = 25;
const PRIORITY_TIER_CORE_BASE: u32 = 10;
const PRIORITY_TIER_STANDARD_BASE: u32 = 0;
const PRIORITY_SURVIVOR_WEIGHT: u32 = 3;
const PRIORITY_SURVIVOR_COUNT_CAP: u32 = 1_000;
const CLUSTER_FINGERPRINT_PREFIX: &str = "mutation:cluster:";
const CLUSTER_FINGERPRINT_HASH_BYTES: usize = 8;
const MUTANTS_SKIP_ATTRIBUTE: &str = "#[mutants::skip]";

const _: () = assert!(CLUSTER_SAMPLE_DIFFS_MAX > 0);
const _: () = assert!(CLUSTER_SAMPLE_DIFF_BYTES_MAX > 0);
const _: () = assert!(PRIORITY_PREFIXES_MAX > 0);
const _: () = assert!(PRIORITY_TIER_CONFIGURED_BASE > PRIORITY_TIER_SECURITY_BASE);
const _: () = assert!(PRIORITY_TIER_SECURITY_BASE > PRIORITY_TIER_CORE_BASE);
const _: () = assert!(PRIORITY_TIER_CORE_BASE > PRIORITY_TIER_STANDARD_BASE);
const _: () = assert!(
    CLUSTER_FINGERPRINT_PREFIX.len() + 1 + CLUSTER_FINGERPRINT_HASH_BYTES * 2
        < database::types::insights::INSIGHT_FINGERPRINT_BYTES_MAX
);

pub enum Scope {
    Project(database::types::ProjectId),
    Run(database::types::RunId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PriorityTier {
    Standard,
    Core,
    Security,
    Configured,
}

impl PriorityTier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Core => "core",
            Self::Security => "security",
            Self::Configured => "configured",
        }
    }

    #[must_use]
    pub const fn base_score(self) -> u32 {
        match self {
            Self::Standard => PRIORITY_TIER_STANDARD_BASE,
            Self::Core => PRIORITY_TIER_CORE_BASE,
            Self::Security => PRIORITY_TIER_SECURITY_BASE,
            Self::Configured => PRIORITY_TIER_CONFIGURED_BASE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CosmeticReason {
    DisplayOrDebugFormatting,
    LoggingOrTracing,
    TelemetryOrMetrics,
}

impl CosmeticReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DisplayOrDebugFormatting => "display_or_debug_formatting",
            Self::LoggingOrTracing => "logging_or_tracing",
            Self::TelemetryOrMetrics => "telemetry_or_metrics",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::DisplayOrDebugFormatting => "Display / Debug formatting",
            Self::LoggingOrTracing => "Logging / tracing",
            Self::TelemetryOrMetrics => "Telemetry / metrics",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriorityConfig {
    priority_path_prefixes: Vec<String>,
}

impl PriorityConfig {
    #[must_use]
    pub fn new(prefixes: impl IntoIterator<Item = String>) -> Self {
        let mut seen = std::collections::BTreeSet::new();
        let mut normalized = Vec::new();
        for raw in prefixes {
            if normalized.len() >= PRIORITY_PREFIXES_MAX {
                break;
            }
            let trimmed = raw.trim().trim_matches('/');
            if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                continue;
            }
            if seen.insert(trimmed.to_owned()) {
                normalized.push(trimmed.to_owned());
            }
        }
        assert!(normalized.len() <= PRIORITY_PREFIXES_MAX);
        Self { priority_path_prefixes: normalized }
    }

    #[must_use]
    pub fn from_project_config(config: &project_config::ProjectConfig) -> Self {
        Self::new(config.mutation_triage().priority_path_prefixes().iter().cloned())
    }

    #[must_use]
    pub fn from_toml(toml_text: &str) -> Self {
        match project_config::parse(toml_text) {
            Ok(config) => Self::from_project_config(&config),
            Err(_) => Self::default(),
        }
    }

    #[must_use]
    pub fn from_project_row(project: &database::queries::projects::ProjectRow) -> Self {
        project
            .config_override_toml
            .as_ref()
            .or(project.synced_config_toml.as_ref())
            .map_or_else(Self::default, |toml| Self::from_toml(toml.as_str()))
    }

    #[must_use]
    pub fn priority_path_prefixes(&self) -> &[String] {
        &self.priority_path_prefixes
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutantKindCount {
    pub kind: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExclusionSnippets {
    pub exclude_re: String,
    pub mutants_toml: String,
    pub skip_attribute: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusteredMutant {
    pub mutant: artifacts::mutants::SurvivingMutant,
    pub kind: String,
    pub newly_missed: bool,
    pub cosmetic_reason: Option<CosmeticReason>,
    pub exclusion: ExclusionSnippets,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurvivorCluster {
    pub package: String,
    pub file: String,
    pub function_name: Option<String>,
    pub fingerprint: database::types::insights::InsightFingerprint,
    pub survivor_count: u32,
    pub newly_missed_count: u32,
    pub priority_tier: PriorityTier,
    pub priority_score: u32,
    pub cosmetic: bool,
    pub cosmetic_reasons: Vec<CosmeticReason>,
    pub mutant_kinds: Vec<MutantKindCount>,
    pub sample_diffs: Vec<String>,
    pub exclusion: ExclusionSnippets,
    pub mutants: Vec<ClusteredMutant>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusteredSurvivors {
    pub actionable: Vec<SurvivorCluster>,
    pub cosmetic: Vec<SurvivorCluster>,
    pub actionable_survivor_count: u32,
    pub cosmetic_survivor_count: u32,
}

#[must_use]
pub fn infer_package(package: Option<&str>, file: &str) -> String {
    if let Some(raw) = package {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    match file.split_once('/') {
        Some((first, _)) if !first.is_empty() && first != "src" && first != "." => first.to_owned(),
        _ => "root".to_owned(),
    }
}

#[must_use]
pub fn infer_mutant_kind(mutant: &artifacts::mutants::SurvivingMutant) -> String {
    if let Some(genre) = mutant.genre.as_deref() {
        let trimmed = genre.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let replacement = mutant.replacement.trim();
    if replacement.starts_with("delete match arm") {
        return "MatchArm".to_owned();
    }
    if replacement == "delete !" || replacement == "delete -" || replacement.starts_with("delete !")
    {
        return "UnaryOperator".to_owned();
    }
    if matches!(
        replacement,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "=="
            | "!="
            | "<"
            | "<="
            | ">"
            | ">="
            | "&&"
            | "||"
            | "&"
            | "|"
            | "^"
            | "<<"
            | ">>"
    ) {
        return "BinaryOperator".to_owned();
    }
    if let Some((_, rhs)) = replacement.split_once(" with ") {
        let rhs_trimmed = rhs.trim();
        if matches!(
            rhs_trimmed,
            "+" | "-"
                | "*"
                | "/"
                | "%"
                | "=="
                | "!="
                | "<"
                | "<="
                | ">"
                | ">="
                | "&&"
                | "||"
                | "&"
                | "|"
                | "^"
                | "<<"
                | ">>"
        ) {
            return "BinaryOperator".to_owned();
        }
        return "FnValue".to_owned();
    }
    if replacement.starts_with("replace ") {
        return "FnValue".to_owned();
    }
    "Other".to_owned()
}

fn is_formatting_trait_function(fn_name: &str) -> bool {
    const FORMATTING_TRAITS: &[&str] = &[
        "Display for ",
        "Debug for ",
        "LowerHex for ",
        "UpperHex for ",
        "Octal for ",
        "Binary for ",
        "Pointer for ",
        "LowerExp for ",
        "UpperExp for ",
    ];
    if FORMATTING_TRAITS.iter().any(|trait_marker| fn_name.contains(trait_marker)) {
        return true;
    }
    fn_name.ends_with("::fmt")
        && (fn_name.contains("fmt::") || fn_name.contains("Display") || fn_name.contains("Debug"))
}

fn extract_removed_diff_lines(diff: &str) -> Vec<&str> {
    let mut removed = Vec::new();
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix('-')
            && !line.starts_with("--- ")
        {
            let trimmed = rest.trim();
            if !trimmed.is_empty()
                && !matches!(trimmed, "{" | "}" | ");" | ")" | "};" | "}," | ";" | ",")
            {
                removed.push(trimmed);
            }
        }
    }
    removed
}

fn is_logging_line(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "tracing::trace!",
        "tracing::debug!",
        "tracing::info!",
        "tracing::warn!",
        "tracing::error!",
        "tracing::event!",
        "tracing::span!",
        "tracing::trace_span!",
        "tracing::debug_span!",
        "tracing::info_span!",
        "tracing::warn_span!",
        "tracing::error_span!",
        "log::trace!",
        "log::debug!",
        "log::info!",
        "log::warn!",
        "log::error!",
        "eprintln!",
        "eprint!",
        "println!",
        "print!",
        "dbg!",
        "trace!(",
        "debug!(",
        "info!(",
        "warn!(",
        "error!(",
        "#[tracing::instrument",
    ];
    PREFIXES.iter().any(|prefix| line.starts_with(prefix))
}

fn is_telemetry_line(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "metrics::counter!",
        "metrics::gauge!",
        "metrics::histogram!",
        "metrics::describe_counter!",
        "metrics::describe_gauge!",
        "metrics::describe_histogram!",
        "opentelemetry::",
    ];
    PREFIXES.iter().any(|prefix| line.starts_with(prefix))
}

fn is_formatting_line(line: &str) -> bool {
    line.starts_with("write!(")
        || line.starts_with("writeln!(")
        || line.contains(".write_str(")
        || line.contains(".debug_struct(")
        || line.contains(".debug_tuple(")
        || line.contains(".debug_list(")
        || line.contains(".debug_map(")
        || line.contains(".debug_set(")
        || line.contains("Formatter")
}

fn is_void_or_ok_unit_replacement(replacement: &str) -> bool {
    let trimmed = replacement.trim();
    trimmed == "()"
        || trimmed == "Ok(())"
        || trimmed == "Ok(Default::default())"
        || trimmed.ends_with(" with ()")
        || trimmed.ends_with(" with Ok(())")
        || trimmed.ends_with(" with Ok(Default::default())")
}

#[must_use]
pub fn classify_cosmetic(mutant: &artifacts::mutants::SurvivingMutant) -> Option<CosmeticReason> {
    if let Some(fn_name) = mutant.function_name.as_deref() {
        let trimmed_fn = fn_name.trim();
        if is_formatting_trait_function(trimmed_fn) {
            return Some(CosmeticReason::DisplayOrDebugFormatting);
        }
        if is_void_or_ok_unit_replacement(&mutant.replacement) {
            let leaf = trimmed_fn.rsplit("::").next().unwrap_or(trimmed_fn).to_ascii_lowercase();
            if leaf.starts_with("log_")
                || leaf == "init_logging"
                || leaf == "init_tracing"
                || leaf == "setup_logging"
            {
                return Some(CosmeticReason::LoggingOrTracing);
            }
            if leaf.starts_with("record_metric")
                || leaf.starts_with("emit_metric")
                || leaf.starts_with("observe_metric")
            {
                return Some(CosmeticReason::TelemetryOrMetrics);
            }
        }
    }

    if let Some(diff) = mutant.diff.as_deref() {
        let removed = extract_removed_diff_lines(diff);
        if !removed.is_empty() {
            if removed.iter().all(|line| is_logging_line(line))
                || (is_logging_line(removed[0])
                    && !removed[1..].iter().any(|line| {
                        line.starts_with("if ")
                            || line.starts_with("return ")
                            || line.starts_with("match ")
                    }))
            {
                return Some(CosmeticReason::LoggingOrTracing);
            }
            if removed.iter().all(|line| is_telemetry_line(line)) {
                return Some(CosmeticReason::TelemetryOrMetrics);
            }
            if let Some(fn_name) = mutant.function_name.as_deref()
                && (fn_name == "fmt" || fn_name.ends_with("::fmt"))
                && removed.iter().any(|line| is_formatting_line(line))
            {
                return Some(CosmeticReason::DisplayOrDebugFormatting);
            }
        }
    }

    None
}

fn path_matches_prefix(path: &str, package: &str, prefix: &str) -> bool {
    if path == prefix || package == prefix {
        return true;
    }
    path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
}

fn is_security_segment(segment: &str) -> bool {
    const EXACT: &[&str] = &[
        "seal",
        "password",
        "totp",
        "webauthn",
        "blind_index",
        "keytext",
        "admin_sessions",
        "admin_passkeys",
        "admin_passkey_sign_in",
        "admin_permissions",
        "admin_totp",
        "admin_step_up",
        "mcp_tokens",
        "auth",
        "authn",
        "authz",
        "security",
        "crypto",
        "cipher",
        "cbor",
        "cose",
        "jwt",
        "hmac",
        "oauth",
        "rbac",
        "acl",
        "tls",
        "webhook",
        "secrets",
        "trust",
        "policy",
        "signature",
    ];
    const TOKENS: &[&str] = &[
        "auth",
        "authn",
        "authz",
        "security",
        "crypto",
        "cipher",
        "password",
        "totp",
        "webauthn",
        "passkey",
        "passkeys",
        "permission",
        "permissions",
        "session",
        "sessions",
        "token",
        "tokens",
        "webhook",
        "signature",
        "secret",
        "secrets",
        "jwt",
        "hmac",
        "oauth",
        "rbac",
        "acl",
        "cbor",
        "cose",
        "sanitize",
    ];
    let lower = segment.to_ascii_lowercase();
    let stem = lower.strip_suffix(".rs").unwrap_or(&lower);
    if EXACT.contains(&stem) {
        return true;
    }
    stem.split(['_', '-']).any(|token| TOKENS.contains(&token))
}

fn is_core_segment(segment: &str) -> bool {
    const CORE: &[&str] = &[
        "database",
        "database_runtime",
        "features",
        "handlers",
        "scheduler",
        "runner",
        "sentinel",
        "worker",
        "artifacts",
        "project_config",
        "core",
        "engine",
        "server",
        "api",
        "state",
        "protocol",
        "parser",
        "codec",
        "storage",
        "queries",
        "transactions",
    ];
    let lower = segment.to_ascii_lowercase();
    let stem = lower.strip_suffix(".rs").unwrap_or(&lower);
    CORE.contains(&stem)
}

#[must_use]
pub fn classify_priority_tier(package: &str, file: &str, config: &PriorityConfig) -> PriorityTier {
    if config.priority_path_prefixes.iter().any(|prefix| path_matches_prefix(file, package, prefix))
    {
        return PriorityTier::Configured;
    }
    if is_security_segment(package) || file.split('/').any(is_security_segment) {
        return PriorityTier::Security;
    }
    if is_core_segment(package)
        || file.split('/').any(is_core_segment)
        || (package == "root" && file.starts_with("src/"))
    {
        return PriorityTier::Core;
    }
    PriorityTier::Standard
}

#[must_use]
pub fn compute_priority_score(tier: PriorityTier, survivor_count: u32) -> u32 {
    let capped = survivor_count.min(PRIORITY_SURVIVOR_COUNT_CAP);
    tier.base_score().saturating_add(capped.saturating_mul(PRIORITY_SURVIVOR_WEIGHT))
}

fn escape_regex_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn format_toml_string(raw: &str) -> String {
    let sanitized: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    if !sanitized.contains('\'') {
        return format!("'{sanitized}'");
    }
    let mut escaped = String::with_capacity(sanitized.len() + 4);
    escaped.push('"');
    for ch in sanitized.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            other => escaped.push(other),
        }
    }
    escaped.push('"');
    escaped
}

#[must_use]
pub fn build_cluster_exclusions(file: &str, function_name: Option<&str>) -> ExclusionSnippets {
    let escaped_file = escape_regex_literal(file);
    let exclude_re = match function_name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(fn_name) => format!("{escaped_file}:.*{}", escape_regex_literal(fn_name)),
        None => format!("^{escaped_file}:"),
    };
    let mutants_toml = format!("exclude_re = [\n  {},\n]", format_toml_string(&exclude_re));
    ExclusionSnippets {
        exclude_re,
        mutants_toml,
        skip_attribute: MUTANTS_SKIP_ATTRIBUTE.to_owned(),
    }
}

#[must_use]
pub fn build_mutant_exclusions(mutant: &artifacts::mutants::SurvivingMutant) -> ExclusionSnippets {
    let escaped_file = escape_regex_literal(mutant.file.as_ref());
    let exclude_re = format!("^{escaped_file}:{}:{}:", mutant.line(), mutant.column());
    let mutants_toml = format!("exclude_re = [\n  {},\n]", format_toml_string(&exclude_re));
    ExclusionSnippets {
        exclude_re,
        mutants_toml,
        skip_attribute: MUTANTS_SKIP_ATTRIBUTE.to_owned(),
    }
}

#[must_use]
pub fn cluster_fingerprint(
    package: &str,
    file: &str,
    function_name: Option<&str>,
) -> database::types::insights::InsightFingerprint {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hasher = sha2::Sha256::new();
    hasher.update(package.as_bytes());
    hasher.update([0_u8]);
    hasher.update(file.as_bytes());
    hasher.update([0_u8]);
    if let Some(name) = function_name {
        hasher.update(name.as_bytes());
    }
    let digest = hasher.finalize();
    let mut hash_hex = String::with_capacity(CLUSTER_FINGERPRINT_HASH_BYTES * 2);
    for &byte in &digest[..CLUSTER_FINGERPRINT_HASH_BYTES] {
        hash_hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hash_hex.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    assert_eq!(hash_hex.len(), CLUSTER_FINGERPRINT_HASH_BYTES * 2);

    let max_body = database::types::insights::INSIGHT_FINGERPRINT_BYTES_MAX
        - CLUSTER_FINGERPRINT_PREFIX.len()
        - 1
        - hash_hex.len();
    let mut body = String::with_capacity(max_body);
    let raw_body = match function_name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("{file}:{name}"),
        None => file.to_owned(),
    };
    for ch in raw_body.chars() {
        if body.len() >= max_body {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        let mapped = if matches!(lower, 'a'..='z' | '0'..='9' | '.' | '_' | ':' | '/' | '-') {
            lower
        } else {
            '-'
        };
        body.push(mapped);
    }
    let candidate = if body.is_empty() {
        format!("{CLUSTER_FINGERPRINT_PREFIX}{hash_hex}")
    } else {
        format!("{CLUSTER_FINGERPRINT_PREFIX}{body}:{hash_hex}")
    };
    assert!(candidate.len() <= database::types::insights::INSIGHT_FINGERPRINT_BYTES_MAX);
    database::types::insights::InsightFingerprint::parse(candidate)
        .unwrap_or_else(|_| unreachable!("cluster fingerprint satisfies InsightFingerprint bounds"))
}

fn truncate_diff(diff: &str) -> String {
    if diff.len() <= CLUSTER_SAMPLE_DIFF_BYTES_MAX {
        return diff.to_owned();
    }
    let mut cut = CLUSTER_SAMPLE_DIFF_BYTES_MAX;
    while cut > 0 && !diff.is_char_boundary(cut) {
        cut -= 1;
    }
    diff[..cut].to_owned()
}

struct ClusterAccumulator {
    package: String,
    file: String,
    function_name: Option<String>,
    cosmetic: bool,
    newly_missed_count: u32,
    cosmetic_reasons: std::collections::BTreeSet<CosmeticReason>,
    kind_counts: std::collections::BTreeMap<String, u32>,
    sample_diffs: Vec<String>,
    mutants: Vec<ClusteredMutant>,
}

impl ClusterAccumulator {
    fn into_cluster(self, config: &PriorityConfig) -> SurvivorCluster {
        let survivor_count = u32::try_from(self.mutants.len()).unwrap_or(u32::MAX);
        assert!(survivor_count > 0);
        let priority_tier = classify_priority_tier(&self.package, &self.file, config);
        let priority_score = compute_priority_score(priority_tier, survivor_count);
        let mut mutant_kinds: Vec<MutantKindCount> = self
            .kind_counts
            .into_iter()
            .map(|(kind, count)| MutantKindCount { kind, count })
            .collect();
        mutant_kinds.sort_by(|left, right| {
            right.count.cmp(&left.count).then_with(|| left.kind.cmp(&right.kind))
        });
        let exclusion = build_cluster_exclusions(&self.file, self.function_name.as_deref());
        let fingerprint =
            cluster_fingerprint(&self.package, &self.file, self.function_name.as_deref());
        SurvivorCluster {
            package: self.package,
            file: self.file,
            function_name: self.function_name,
            fingerprint,
            survivor_count,
            newly_missed_count: self.newly_missed_count,
            priority_tier,
            priority_score,
            cosmetic: self.cosmetic,
            cosmetic_reasons: self.cosmetic_reasons.into_iter().collect(),
            mutant_kinds,
            sample_diffs: self.sample_diffs,
            exclusion,
            mutants: self.mutants,
        }
    }
}

fn sort_clusters(clusters: &mut [SurvivorCluster]) {
    clusters.sort_by(|left, right| {
        right
            .priority_score
            .cmp(&left.priority_score)
            .then_with(|| right.priority_tier.cmp(&left.priority_tier))
            .then_with(|| right.survivor_count.cmp(&left.survivor_count))
            .then_with(|| right.newly_missed_count.cmp(&left.newly_missed_count))
            .then_with(|| left.package.cmp(&right.package))
            .then_with(|| left.file.cmp(&right.file))
            .then_with(|| left.function_name.cmp(&right.function_name))
    });
}

#[must_use]
pub fn cluster_survivors(
    mutants: &[artifacts::mutants::SurvivingMutant],
    newly_missed: &std::collections::BTreeSet<artifacts::mutants::MutantKey>,
    config: &PriorityConfig,
) -> ClusteredSurvivors {
    type ClusterKey = (bool, String, String, Option<String>);
    assert!(mutants.len() <= artifacts::mutants::OUTCOMES_MAX);
    let mut groups: std::collections::BTreeMap<ClusterKey, ClusterAccumulator> =
        std::collections::BTreeMap::new();

    for mutant in mutants {
        let file = mutant.file.to_string();
        let package = infer_package(mutant.package.as_deref(), &file);
        let function_name = mutant
            .function_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let cosmetic_reason = classify_cosmetic(mutant);
        let cosmetic = cosmetic_reason.is_some();
        let is_new = newly_missed.contains(&mutant.key());
        let kind = infer_mutant_kind(mutant);
        let exclusion = build_mutant_exclusions(mutant);

        let key = (cosmetic, package.clone(), file.clone(), function_name.clone());
        let entry = groups.entry(key).or_insert_with(|| ClusterAccumulator {
            package,
            file,
            function_name,
            cosmetic,
            newly_missed_count: 0,
            cosmetic_reasons: std::collections::BTreeSet::new(),
            kind_counts: std::collections::BTreeMap::new(),
            sample_diffs: Vec::new(),
            mutants: Vec::new(),
        });
        if is_new {
            entry.newly_missed_count = entry.newly_missed_count.saturating_add(1);
        }
        if let Some(reason) = cosmetic_reason {
            entry.cosmetic_reasons.insert(reason);
        }
        *entry.kind_counts.entry(kind.clone()).or_insert(0) += 1;
        if entry.sample_diffs.len() < CLUSTER_SAMPLE_DIFFS_MAX
            && let Some(diff) = mutant.diff.as_deref()
            && !diff.trim().is_empty()
        {
            entry.sample_diffs.push(truncate_diff(diff));
        }
        entry.mutants.push(ClusteredMutant {
            mutant: mutant.clone(),
            kind,
            newly_missed: is_new,
            cosmetic_reason,
            exclusion,
        });
    }

    let mut actionable = Vec::new();
    let mut cosmetic = Vec::new();
    let mut actionable_survivor_count: u32 = 0;
    let mut cosmetic_survivor_count: u32 = 0;
    for accumulator in groups.into_values() {
        let cluster = accumulator.into_cluster(config);
        if cluster.cosmetic {
            cosmetic_survivor_count =
                cosmetic_survivor_count.saturating_add(cluster.survivor_count);
            cosmetic.push(cluster);
        } else {
            actionable_survivor_count =
                actionable_survivor_count.saturating_add(cluster.survivor_count);
            actionable.push(cluster);
        }
    }
    sort_clusters(&mut actionable);
    sort_clusters(&mut cosmetic);
    assert_eq!(
        usize::try_from(actionable_survivor_count.saturating_add(cosmetic_survivor_count))
            .unwrap_or(usize::MAX),
        mutants.len()
    );
    ClusteredSurvivors { actionable, cosmetic, actionable_survivor_count, cosmetic_survivor_count }
}

#[must_use]
pub fn job_shard(job: &database::queries::runs::JobRow) -> Option<database::types::MutationShard> {
    database::types::MutationShard::from_spec_json(&job.spec_json)
}

pub async fn list_jobs(
    pool: &database::Pool,
    scope: Scope,
) -> Result<Vec<database::queries::runs::JobRow>, database::Error> {
    pool.read(async move |connection| match scope {
        Scope::Project(id) => database::queries::runs::latest_mutation_jobs(connection, id).await,
        Scope::Run(id) => {
            let mut jobs = database::queries::runs::list_jobs_for_run(connection, id).await?;
            jobs.retain(|job| {
                job.kind == database::types::JobKind::Mutation && job.state.is_terminal()
            });
            Ok(jobs)
        },
    })
    .await
}

pub struct Report {
    pub current: artifacts::mutants::MutationReport,
    pub total: Option<u64>,
    pub comparison: Option<Comparison>,
    pub clusters: ClusteredSurvivors,
}

pub struct Comparison {
    pub run_id: database::types::RunId,
    pub newly_missed: std::collections::BTreeSet<artifacts::mutants::MutantKey>,
}

fn parse_validated_report(
    job: &database::queries::runs::JobRow,
    bytes: &[u8],
) -> Option<artifacts::mutants::MutationReport> {
    let report = match serde_json::from_slice::<artifacts::mutants::MutationReport>(bytes) {
        Ok(report) => report,
        Err(error) => {
            tracing::warn!(job_id = *job.id, %error, "invalid mutation report");
            return None;
        },
    };
    let tested = report.total();
    if tested > u64::try_from(artifacts::mutants::OUTCOMES_MAX).unwrap_or_else(|_| unreachable!())
        || job.summary_json["tested"].as_u64() != Some(tested)
        || job.summary_json["total"].as_u64().is_some_and(|total| tested > total)
    {
        tracing::warn!(job_id = *job.id, "inconsistent mutation counts");
        return None;
    }
    Some(report)
}

fn report_path(
    job: &database::queries::runs::JobRow,
) -> Option<database::types::ArtifactRelativePath> {
    let path = job.summary_json["report_path"].as_str()?;
    let Ok(parsed) = path.parse::<database::types::ArtifactRelativePath>() else {
        tracing::warn!(job_id = *job.id, "invalid mutation report path");
        return None;
    };
    Some(parsed)
}

pub(crate) async fn load_report_within(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
    max_bytes: u64,
) -> Result<Option<(artifacts::mutants::MutationReport, u64)>, database::Error> {
    if max_bytes == 0 {
        return Ok(None);
    }
    let Some(path) = report_path(job) else {
        return Ok(None);
    };
    let cap_i64 = i64::try_from(max_bytes).unwrap_or(i64::MAX);
    let cap = database::types::NonNegativeBigint::try_from(cap_i64)
        .unwrap_or_else(|_| unreachable!("positive u64 capped to i64::MAX is non-negative"));
    let Some(bytes) =
        database::queries::runs::mutation_report_payload_if_within(connection, job.id, &path, cap)
            .await?
    else {
        return Ok(None);
    };
    let bytes_len =
        u64::try_from(bytes.len()).unwrap_or_else(|_| unreachable!("payload len fits in u64"));
    Ok(parse_validated_report(job, &bytes).map(|report| (report, bytes_len)))
}

pub(crate) async fn load_report(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
) -> Result<Option<artifacts::mutants::MutationReport>, database::Error> {
    let Some(path) = report_path(job) else {
        return Ok(None);
    };
    let Some(bytes) =
        database::queries::runs::mutation_report_payload(connection, job.id, &path).await?
    else {
        return Ok(None);
    };
    Ok(parse_validated_report(job, &bytes))
}

#[must_use]
pub enum GetReportOutcome {
    Found(Report),
    Unavailable,
}

pub async fn get_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<GetReportOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(job) = database::queries::fuzz::get_job_by_id(connection, job_id).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        if job.kind != database::types::JobKind::Mutation || !job.state.is_terminal() {
            return Ok(GetReportOutcome::Unavailable);
        }
        let Some(current) = load_report(connection, &job).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let Some(run) = database::queries::fuzz::get_run_by_id(connection, job.run_id).await?
        else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let total = job.summary_json["total"].as_u64();
        let comparison = if let Some(previous) =
            database::queries::runs::previous_mutation_job(connection, run.project_id, &job).await?
            && let Some(report) = load_report(connection, &previous).await?
        {
            let keys: std::collections::BTreeSet<_> = report
                .missed_mutants
                .iter()
                .map(artifacts::mutants::SurvivingMutant::key)
                .collect();
            let newly_missed = current
                .missed_mutants
                .iter()
                .map(artifacts::mutants::SurvivingMutant::key)
                .filter(|key| !keys.contains(key))
                .collect();
            Some(Comparison { run_id: previous.run_id, newly_missed })
        } else {
            None
        };
        let priority_config = database::queries::projects::get_by_id(connection, run.project_id)
            .await?
            .as_ref()
            .map_or_default(PriorityConfig::from_project_row);
        let empty_new = std::collections::BTreeSet::new();
        let newly_missed_ref = comparison.as_ref().map_or(&empty_new, |cmp| &cmp.newly_missed);
        let clusters =
            cluster_survivors(&current.missed_mutants, newly_missed_ref, &priority_config);
        Ok(GetReportOutcome::Found(Report { current, total, comparison, clusters }))
    })
    .await
}

#[cfg(test)]
mod tests {
    fn mutant(
        package: Option<&str>,
        file: &str,
        line: u32,
        column: u32,
        function_name: Option<&str>,
        replacement: &str,
        genre: Option<&str>,
        diff: Option<&str>,
    ) -> artifacts::mutants::SurvivingMutant {
        let loc = artifacts::mutants::Location { line, column };
        artifacts::mutants::SurvivingMutant {
            package: package.map(str::to_owned),
            file: artifacts::layout::RelativePath::parse(file).unwrap(),
            span: artifacts::mutants::Span::new(loc, loc).unwrap(),
            function_name: function_name.map(str::to_owned),
            replacement: replacement.to_owned(),
            genre: genre.map(str::to_owned),
            diff_path: None,
            diff: diff.map(str::to_owned),
        }
    }

    #[test]
    fn groups_by_package_file_function_and_ranks_by_priority_and_size() {
        let mutants = vec![
            mutant(
                Some("misc"),
                "misc/src/helper.rs",
                10,
                5,
                Some("format_csv"),
                "replace == with !=",
                Some("BinaryOperator"),
                Some("-if a == b\n+if a != b"),
            ),
            mutant(
                Some("misc"),
                "misc/src/helper.rs",
                12,
                5,
                Some("format_csv"),
                "replace + with -",
                Some("BinaryOperator"),
                Some("-a + b\n+a - b"),
            ),
            mutant(
                Some("seal"),
                "seal/src/lib.rs",
                40,
                9,
                Some("open"),
                "replace == with !=",
                Some("BinaryOperator"),
                Some("-if tag == expected\n+if tag != expected"),
            ),
            mutant(
                Some("seal"),
                "seal/src/lib.rs",
                44,
                9,
                Some("open"),
                "delete !",
                Some("UnaryOperator"),
                Some("-if !valid\n+if valid"),
            ),
            mutant(
                Some("billing"),
                "billing/src/ledger.rs",
                20,
                3,
                Some("apply_charge"),
                "replace < with <=",
                None,
                Some("-if amount < 0\n+if amount <= 0"),
            ),
            mutant(
                Some("billing"),
                "billing/src/ledger.rs",
                25,
                3,
                Some("apply_charge"),
                "replace + with -",
                None,
                Some("-total + amount\n+total - amount"),
            ),
        ];

        let config = super::PriorityConfig::new(["billing/src".to_owned()]);
        let clustered =
            super::cluster_survivors(&mutants, &std::collections::BTreeSet::new(), &config);

        assert_eq!(clustered.actionable.len(), 3);
        assert_eq!(clustered.cosmetic.len(), 0);
        assert_eq!(clustered.actionable_survivor_count, 6);

        assert_eq!(clustered.actionable[0].package, "billing");
        assert_eq!(clustered.actionable[0].priority_tier, super::PriorityTier::Configured);
        assert_eq!(clustered.actionable[0].survivor_count, 2);
        assert_eq!(clustered.actionable[0].mutant_kinds[0].kind, "BinaryOperator");
        assert_eq!(clustered.actionable[0].mutant_kinds[0].count, 2);

        assert_eq!(clustered.actionable[1].package, "seal");
        assert_eq!(clustered.actionable[1].priority_tier, super::PriorityTier::Security);
        assert_eq!(clustered.actionable[1].survivor_count, 2);
        assert_eq!(clustered.actionable[1].sample_diffs.len(), 2);

        assert_eq!(clustered.actionable[2].package, "misc");
        assert_eq!(clustered.actionable[2].priority_tier, super::PriorityTier::Standard);
        assert_eq!(clustered.actionable[2].survivor_count, 2);
    }

    #[test]
    fn separates_cosmetic_mutants_and_generates_copyable_exclusion_snippets() {
        let mutants = vec![
            mutant(
                Some("database"),
                "database/src/error.rs",
                14,
                5,
                Some("<impl std::fmt::Display for Error>::fmt"),
                "replace <impl std::fmt::Display for Error>::fmt with Ok(Default::default())",
                Some("FnValue"),
                Some("-write!(formatter, \"db error\")\n+Ok(Default::default())"),
            ),
            mutant(
                Some("features"),
                "features/src/mutants.rs",
                90,
                9,
                Some("parse_validated_report"),
                "replace () with ()",
                Some("FnValue"),
                Some("-tracing::warn!(job_id = *job.id, \"invalid mutation report\");\n+();"),
            ),
            mutant(
                Some("features"),
                "features/src/mutants.rs",
                95,
                9,
                Some("parse_validated_report"),
                "replace > with >=",
                Some("BinaryOperator"),
                Some("-if tested > max\n+if tested >= max"),
            ),
        ];

        let clustered = super::cluster_survivors(
            &mutants,
            &std::collections::BTreeSet::new(),
            &super::PriorityConfig::default(),
        );

        assert_eq!(clustered.actionable.len(), 1);
        assert_eq!(clustered.actionable_survivor_count, 1);
        assert_eq!(
            clustered.actionable[0].function_name.as_deref(),
            Some("parse_validated_report")
        );

        assert_eq!(clustered.cosmetic.len(), 2);
        assert_eq!(clustered.cosmetic_survivor_count, 2);

        let display_cluster = clustered
            .cosmetic
            .iter()
            .find(|c| c.file == "database/src/error.rs")
            .expect("display cluster present");
        assert_eq!(
            display_cluster.cosmetic_reasons,
            vec![super::CosmeticReason::DisplayOrDebugFormatting]
        );
        assert!(display_cluster.exclusion.exclude_re.contains(r"database/src/error\.rs"));
        assert!(display_cluster.exclusion.exclude_re.contains("Display for Error"));
        assert!(display_cluster.exclusion.mutants_toml.contains("exclude_re = ["));
        assert_eq!(display_cluster.exclusion.skip_attribute, "#[mutants::skip]");

        let logging_cluster = clustered
            .cosmetic
            .iter()
            .find(|c| c.file == "features/src/mutants.rs")
            .expect("logging cluster present");
        assert_eq!(logging_cluster.cosmetic_reasons, vec![super::CosmeticReason::LoggingOrTracing]);
    }

    #[test]
    fn exclusion_snippets_quote_lifetimes_as_valid_toml() {
        let snippets = super::build_cluster_exclusions(
            "database/src/error.rs",
            Some("<impl std::fmt::Display for RowError<'a>>::fmt"),
        );
        let parsed: toml::Value = toml::from_str(&snippets.mutants_toml).unwrap();
        let arr = parsed["exclude_re"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0].as_str().unwrap(), snippets.exclude_re);
    }

    #[test]
    fn cluster_fingerprint_is_deterministic_and_distinct_per_function() {
        let a = super::cluster_fingerprint("database", "database/src/a.rs", Some("fn_one"));
        let a_again = super::cluster_fingerprint("database", "database/src/a.rs", Some("fn_one"));
        let b = super::cluster_fingerprint("database", "database/src/a.rs", Some("fn_two"));
        let c = super::cluster_fingerprint("database", "database/src/a.rs", None);
        assert_eq!(a, a_again);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert!(a.as_str().starts_with("mutation:cluster:"));
    }

    #[test]
    fn ranks_larger_clusters_higher_within_same_priority_and_tags_telemetry_cosmetic() {
        let mut mutants = Vec::new();
        for line in 10..20 {
            mutants.push(mutant(
                Some("scheduler"),
                "scheduler/src/pack.rs",
                line,
                5,
                Some("pack_slots"),
                "replace < with <=",
                Some("BinaryOperator"),
                Some("-if a < b\n+if a <= b"),
            ));
        }
        mutants.push(mutant(
            Some("scheduler"),
            "scheduler/src/pack.rs",
            50,
            5,
            Some("small_helper"),
            "replace + with -",
            Some("BinaryOperator"),
            Some("-x + 1\n+x - 1"),
        ));
        mutants.push(mutant(
            Some("scheduler"),
            "scheduler/src/pack.rs",
            60,
            5,
            Some("pack_slots"),
            "replace () with ()",
            Some("FnValue"),
            Some("-metrics::counter!(\"slots_packed\").increment(1);\n+();"),
        ));
        mutants.push(mutant(
            None,
            "src/module_level.rs",
            5,
            1,
            None,
            "delete !",
            None,
            Some("-!flag\n+flag"),
        ));

        let clustered = super::cluster_survivors(
            &mutants,
            &std::collections::BTreeSet::new(),
            &super::PriorityConfig::default(),
        );
        assert_eq!(clustered.actionable.len(), 3);
        assert_eq!(clustered.actionable[0].function_name.as_deref(), Some("pack_slots"));
        assert_eq!(clustered.actionable[0].survivor_count, 10);
        assert_eq!(clustered.actionable[0].sample_diffs.len(), super::CLUSTER_SAMPLE_DIFFS_MAX);
        assert_eq!(clustered.cosmetic.len(), 1);
        assert_eq!(
            clustered.cosmetic[0].cosmetic_reasons,
            vec![super::CosmeticReason::TelemetryOrMetrics]
        );
        let module_cluster = clustered
            .actionable
            .iter()
            .find(|c| c.file == "src/module_level.rs")
            .expect("module cluster present");
        assert_eq!(module_cluster.package, "root");
        assert_eq!(module_cluster.function_name, None);
        assert_eq!(module_cluster.exclusion.exclude_re, r"^src/module_level\.rs:");
    }
}
