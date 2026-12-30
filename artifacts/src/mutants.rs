pub const OUTCOMES_MAX: usize = 100_000;
pub const OUTCOMES_JSON_BYTES_MAX: usize = 32 * 1024 * 1024;

const _: () = assert!(OUTCOMES_MAX > 0);
const _: () = assert!(OUTCOMES_JSON_BYTES_MAX > 0);
const _: () = assert!(usize::BITS <= u64::BITS);

#[derive(Debug)]
pub enum MutantsParseError {
    InputTooLarge { bytes: usize, max: usize },
    InvalidJson(serde_json::Error),
    TooManyOutcomes { count: usize, max: usize },
    UnknownOutcomeSummary(String),
    UnexpectedBaselineSummary(String),
    UnexpectedMutantSummary(String),
    UnsupportedSchemaVersion(String),
    IncompleteRun,
    InvalidFilePath(crate::layout::PathError),
    InvalidDiffPath(crate::layout::PathError),
    InvalidSpan { start: Location, end: Location },
}

impl std::fmt::Display for MutantsParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, max } => {
                write!(formatter, "mutation report JSON is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidJson(error) => write!(formatter, "invalid mutation report JSON: {error}"),
            Self::TooManyOutcomes { count, max } => {
                write!(formatter, "mutation report outcomes count {count} exceeds maximum of {max}")
            },
            Self::UnknownOutcomeSummary(summary) => {
                write!(formatter, "unknown mutation outcome status '{summary}'")
            },
            Self::UnexpectedBaselineSummary(summary) => {
                write!(formatter, "unexpected summary '{summary}' for baseline scenario")
            },
            Self::UnexpectedMutantSummary(summary) => {
                write!(formatter, "unexpected summary '{summary}' for mutant scenario")
            },
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "unsupported stryker report schema version '{version}'")
            },
            Self::IncompleteRun => {
                write!(formatter, "stryker run did not finish: report contains pending mutants")
            },
            Self::InvalidFilePath(error) => {
                write!(formatter, "invalid mutant file path: {error}")
            },
            Self::InvalidDiffPath(error) => {
                write!(formatter, "invalid mutant diff path: {error}")
            },
            Self::InvalidSpan { start, end } => write!(
                formatter,
                "invalid mutant span: end {}:{} precedes start {}:{}",
                end.line, end.column, start.line, start.column
            ),
        }
    }
}

impl std::error::Error for MutantsParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidJson(error) => Some(error),
            Self::InvalidFilePath(error) | Self::InvalidDiffPath(error) => Some(error),
            Self::InputTooLarge { .. }
            | Self::TooManyOutcomes { .. }
            | Self::UnknownOutcomeSummary(_)
            | Self::UnexpectedBaselineSummary(_)
            | Self::UnexpectedMutantSummary(_)
            | Self::UnsupportedSchemaVersion(_)
            | Self::IncompleteRun
            | Self::InvalidSpan { .. } => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Location {
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Span {
    start: Location,
    end: Location,
}

impl Span {
    pub fn new(start: Location, end: Location) -> Result<Self, MutantsParseError> {
        if end < start {
            return Err(MutantsParseError::InvalidSpan { start, end });
        }
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(self) -> Location {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> Location {
        self.end
    }
}

impl<'de> serde::Deserialize<'de> for Span {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <RawSpan as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(raw.start, raw.end).map_err(serde::de::Error::custom)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct MutantKey {
    pub package: Option<String>,
    pub file: crate::layout::RelativePath,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SurvivingMutant {
    pub package: Option<String>,
    pub file: crate::layout::RelativePath,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
    pub genre: Option<String>,
    pub diff_path: Option<crate::layout::RelativePath>,
    pub diff: Option<String>,
}

impl SurvivingMutant {
    #[must_use]
    pub const fn line(&self) -> u32 {
        self.span.start.line
    }

    #[must_use]
    pub const fn column(&self) -> u32 {
        self.span.start.column
    }

    #[must_use]
    pub fn key(&self) -> MutantKey {
        MutantKey {
            package: self.package.clone(),
            file: self.file.clone(),
            span: self.span,
            function_name: self.function_name.clone(),
            replacement: self.replacement.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MutationReport {
    pub caught: u64,
    pub unviable: u64,
    pub timeout: u64,
    pub baseline_failed: bool,
    pub missed_mutants: Vec<SurvivingMutant>,
}

impl MutationReport {
    #[must_use]
    pub fn missed(&self) -> u64 {
        usize_to_u64(self.missed_mutants.len())
    }

    #[must_use]
    pub fn total(&self) -> u64 {
        self.caught
            .saturating_add(self.missed())
            .saturating_add(self.unviable)
            .saturating_add(self.timeout)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutcomeSummary {
    Success,
    Failure,
    CaughtMutant,
    MissedMutant,
    Unviable,
    Timeout,
}

impl OutcomeSummary {
    fn parse(raw: &str) -> Result<Self, MutantsParseError> {
        match raw {
            "Success" => Ok(Self::Success),
            "Failure" => Ok(Self::Failure),
            "CaughtMutant" => Ok(Self::CaughtMutant),
            "MissedMutant" => Ok(Self::MissedMutant),
            "Unviable" => Ok(Self::Unviable),
            "Timeout" => Ok(Self::Timeout),
            other => Err(MutantsParseError::UnknownOutcomeSummary(other.to_owned())),
        }
    }
}

#[derive(serde::Deserialize)]
struct RawOutcomesFile {
    outcomes: Vec<RawOutcome>,
}

#[derive(serde::Deserialize)]
struct RawOutcome {
    scenario: RawScenario,
    summary: String,
    #[serde(default)]
    diff_path: Option<String>,
    #[serde(default)]
    diff: Option<String>,
}

#[derive(serde::Deserialize)]
enum RawScenario {
    Baseline,
    Mutant(RawMutant),
}

#[derive(serde::Deserialize)]
struct RawSpan {
    start: Location,
    end: Location,
}

#[derive(serde::Deserialize)]
struct RawMutant {
    #[serde(default)]
    package: Option<String>,
    file: String,
    #[serde(default)]
    function: Option<RawFunction>,
    span: RawSpan,
    replacement: String,
    #[serde(default)]
    genre: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum RawFunction {
    Detailed { function_name: String },
    Name(String),
}

impl RawFunction {
    fn into_name(self) -> String {
        match self {
            Self::Detailed { function_name } | Self::Name(function_name) => function_name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MutationIdentity {
    file: crate::layout::RelativePath,
    scope: MutationScope,
    replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum MutationScope {
    Function(String),
    Unnamed(Location),
}

pub type MutationSite = (MutationIdentity, Location);

fn mutation_site(
    file: crate::layout::RelativePath,
    function: Option<String>,
    location: Location,
    replacement: String,
) -> MutationSite {
    let scope = function.map_or(MutationScope::Unnamed(location), MutationScope::Function);
    (MutationIdentity { file, scope, replacement }, location)
}

impl SurvivingMutant {
    #[must_use]
    pub fn site(&self) -> MutationSite {
        mutation_site(
            self.file.clone(),
            self.function_name.clone(),
            self.span.start(),
            self.replacement.clone(),
        )
    }
}

pub fn parse_inventory(
    bytes: &[u8],
) -> Result<std::collections::BTreeSet<MutationSite>, MutantsParseError> {
    if bytes.len() > OUTCOMES_JSON_BYTES_MAX {
        return Err(MutantsParseError::InputTooLarge {
            bytes: bytes.len(),
            max: OUTCOMES_JSON_BYTES_MAX,
        });
    }
    let mutants: Vec<RawMutant> =
        serde_json::from_slice(bytes).map_err(MutantsParseError::InvalidJson)?;
    if mutants.len() > OUTCOMES_MAX {
        return Err(MutantsParseError::TooManyOutcomes { count: mutants.len(), max: OUTCOMES_MAX });
    }
    mutants
        .into_iter()
        .map(|mutant| {
            let file = crate::layout::RelativePath::parse(&mutant.file)
                .map_err(MutantsParseError::InvalidFilePath)?;
            let span = Span::new(mutant.span.start, mutant.span.end)?;
            Ok(mutation_site(
                file,
                mutant.function.map(RawFunction::into_name),
                span.start(),
                mutant.replacement,
            ))
        })
        .collect()
}

pub fn parse_outcomes_json(json: &str) -> Result<MutationReport, MutantsParseError> {
    parse_outcomes(json, None)
}

#[derive(Default)]
pub struct OutcomeSites {
    pub tested: std::collections::BTreeSet<MutationSite>,
    pub resolved: std::collections::BTreeSet<MutationSite>,
}

pub fn parse_outcomes_with_sites(
    json: &str,
) -> Result<(MutationReport, OutcomeSites), MutantsParseError> {
    let mut sites = OutcomeSites::default();
    let report = parse_outcomes(json, Some(&mut sites))?;
    assert!(sites.resolved.is_subset(&sites.tested));
    assert!(sites.tested.len() <= OUTCOMES_MAX);
    Ok((report, sites))
}

fn parse_outcomes(
    json: &str,
    mut sites: Option<&mut OutcomeSites>,
) -> Result<MutationReport, MutantsParseError> {
    if json.len() > OUTCOMES_JSON_BYTES_MAX {
        return Err(MutantsParseError::InputTooLarge {
            bytes: json.len(),
            max: OUTCOMES_JSON_BYTES_MAX,
        });
    }
    let raw: RawOutcomesFile =
        serde_json::from_str(json).map_err(MutantsParseError::InvalidJson)?;

    if raw.outcomes.len() > OUTCOMES_MAX {
        return Err(MutantsParseError::TooManyOutcomes {
            count: raw.outcomes.len(),
            max: OUTCOMES_MAX,
        });
    }

    let mut caught: u64 = 0;
    let mut unviable: u64 = 0;
    let mut timeout: u64 = 0;
    let mut baseline_failed = false;
    let mut missed_mutants = Vec::new();

    for outcome in raw.outcomes {
        let summary = OutcomeSummary::parse(&outcome.summary)?;
        match outcome.scenario {
            RawScenario::Baseline => match summary {
                OutcomeSummary::Success => {},
                OutcomeSummary::Failure | OutcomeSummary::Timeout | OutcomeSummary::Unviable => {
                    baseline_failed = true;
                },
                OutcomeSummary::CaughtMutant | OutcomeSummary::MissedMutant => {
                    return Err(MutantsParseError::UnexpectedBaselineSummary(outcome.summary));
                },
            },
            RawScenario::Mutant(mutant) => {
                let file = crate::layout::RelativePath::parse(&mutant.file)
                    .map_err(MutantsParseError::InvalidFilePath)?;
                let span = Span::new(mutant.span.start, mutant.span.end)?;
                let diff_path = outcome
                    .diff_path
                    .as_deref()
                    .map(crate::layout::RelativePath::parse)
                    .transpose()
                    .map_err(MutantsParseError::InvalidDiffPath)?;

                let function_name = mutant.function.map(RawFunction::into_name);
                if let Some(sites) = &mut sites {
                    let site = mutation_site(
                        file.clone(),
                        function_name.clone(),
                        span.start(),
                        mutant.replacement.clone(),
                    );
                    if matches!(
                        summary,
                        OutcomeSummary::CaughtMutant | OutcomeSummary::MissedMutant
                    ) {
                        sites.resolved.insert(site.clone());
                    }
                    sites.tested.insert(site);
                }

                match summary {
                    OutcomeSummary::CaughtMutant => {
                        caught = caught.saturating_add(1);
                    },
                    OutcomeSummary::MissedMutant => {
                        missed_mutants.push(SurvivingMutant {
                            package: mutant.package,
                            file,
                            span,
                            function_name,
                            replacement: mutant.replacement,
                            genre: mutant.genre,
                            diff_path,
                            diff: outcome.diff,
                        });
                    },
                    OutcomeSummary::Unviable => {
                        unviable = unviable.saturating_add(1);
                    },
                    OutcomeSummary::Timeout => {
                        timeout = timeout.saturating_add(1);
                    },
                    OutcomeSummary::Success | OutcomeSummary::Failure => {
                        return Err(MutantsParseError::UnexpectedMutantSummary(outcome.summary));
                    },
                }
            },
        }
    }

    sort_missed_mutants(&mut missed_mutants);

    assert!(missed_mutants.len() <= OUTCOMES_MAX);
    let report = MutationReport { caught, unviable, timeout, baseline_failed, missed_mutants };
    assert_eq!(report.total(), report.caught + report.missed() + report.unviable + report.timeout);
    Ok(report)
}

#[derive(serde::Deserialize)]
struct RawStrykerReport {
    #[serde(rename = "schemaVersion")]
    schema_version: String,
    files: std::collections::BTreeMap<String, RawStrykerFile>,
}

#[derive(serde::Deserialize)]
struct RawStrykerFile {
    mutants: Vec<RawStrykerMutant>,
}

#[derive(serde::Deserialize)]
struct RawStrykerMutant {
    #[serde(rename = "mutatorName")]
    mutator_name: String,
    #[serde(default)]
    replacement: Option<String>,
    location: RawSpan,
    status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StrykerStatus {
    Killed,
    Survived,
    NoCoverage,
    Timeout,
    CompileError,
    RuntimeError,
    Ignored,
    Pending,
}

impl StrykerStatus {
    fn parse(raw: &str) -> Result<Self, MutantsParseError> {
        match raw {
            "Killed" => Ok(Self::Killed),
            "Survived" => Ok(Self::Survived),
            "NoCoverage" => Ok(Self::NoCoverage),
            "Timeout" => Ok(Self::Timeout),
            "CompileError" => Ok(Self::CompileError),
            "RuntimeError" => Ok(Self::RuntimeError),
            "Ignored" => Ok(Self::Ignored),
            "Pending" => Ok(Self::Pending),
            other => Err(MutantsParseError::UnknownOutcomeSummary(other.to_owned())),
        }
    }
}

const STRYKER_SCHEMA_VERSION_BYTES_MAX: usize = 32;

const _: () = assert!(STRYKER_SCHEMA_VERSION_BYTES_MAX > 0);

fn is_supported_stryker_schema_version(version: &str) -> bool {
    if version.len() > STRYKER_SCHEMA_VERSION_BYTES_MAX {
        return false;
    }
    let mut parts = version.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    if !matches!(major, "1" | "2") {
        return false;
    }
    let mut extra = 0_usize;
    for part in parts {
        extra += 1;
        if extra > 2 || part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
    }
    true
}

pub fn parse_stryker_report_json(json: &str) -> Result<MutationReport, MutantsParseError> {
    if json.len() > OUTCOMES_JSON_BYTES_MAX {
        return Err(MutantsParseError::InputTooLarge {
            bytes: json.len(),
            max: OUTCOMES_JSON_BYTES_MAX,
        });
    }
    let raw: RawStrykerReport =
        serde_json::from_str(json).map_err(MutantsParseError::InvalidJson)?;

    if !is_supported_stryker_schema_version(&raw.schema_version) {
        return Err(MutantsParseError::UnsupportedSchemaVersion(raw.schema_version));
    }

    if raw.files.len() > OUTCOMES_MAX {
        return Err(MutantsParseError::TooManyOutcomes {
            count: raw.files.len(),
            max: OUTCOMES_MAX,
        });
    }

    let mut total_seen: usize = 0;
    for file_entry in raw.files.values() {
        total_seen = total_seen.saturating_add(file_entry.mutants.len());
        if total_seen > OUTCOMES_MAX {
            return Err(MutantsParseError::TooManyOutcomes {
                count: total_seen,
                max: OUTCOMES_MAX,
            });
        }
    }

    let mut caught: u64 = 0;
    let mut unviable: u64 = 0;
    let mut timeout: u64 = 0;
    let mut missed_mutants = Vec::new();

    for (raw_file, file_entry) in raw.files {
        let file = crate::layout::RelativePath::parse(&raw_file)
            .map_err(MutantsParseError::InvalidFilePath)?;
        for mutant in file_entry.mutants {
            let span = Span::new(mutant.location.start, mutant.location.end)?;
            match StrykerStatus::parse(&mutant.status)? {
                StrykerStatus::Killed => {
                    caught = caught.saturating_add(1);
                },
                StrykerStatus::Survived | StrykerStatus::NoCoverage => {
                    missed_mutants.push(SurvivingMutant {
                        package: None,
                        file: file.clone(),
                        span,
                        function_name: None,
                        replacement: mutant.replacement.unwrap_or_default(),
                        genre: Some(mutant.mutator_name),
                        diff_path: None,
                        diff: None,
                    });
                },
                StrykerStatus::Timeout => {
                    timeout = timeout.saturating_add(1);
                },
                StrykerStatus::CompileError | StrykerStatus::RuntimeError => {
                    unviable = unviable.saturating_add(1);
                },
                StrykerStatus::Ignored => {},
                StrykerStatus::Pending => {
                    return Err(MutantsParseError::IncompleteRun);
                },
            }
        }
    }

    sort_missed_mutants(&mut missed_mutants);

    assert!(missed_mutants.len() <= OUTCOMES_MAX);
    let report =
        MutationReport { caught, unviable, timeout, baseline_failed: false, missed_mutants };
    assert_eq!(report.total(), report.caught + report.missed() + report.unviable + report.timeout);
    Ok(report)
}

fn sort_missed_mutants(missed_mutants: &mut [SurvivingMutant]) {
    assert!(missed_mutants.len() <= OUTCOMES_MAX);
    missed_mutants.sort_by(|left, right| {
        (
            &left.file,
            left.span.start,
            left.span.end,
            &left.package,
            &left.function_name,
            &left.replacement,
            &left.genre,
        )
            .cmp(&(
                &right.file,
                right.span.start,
                right.span.end,
                &right.package,
                &right.function_name,
                &right.replacement,
                &right.genre,
            ))
    });
}

fn usize_to_u64(value: usize) -> u64 {
    let Ok(converted) = u64::try_from(value) else {
        unreachable!("usize fits in u64 on supported targets");
    };
    converted
}

#[cfg(test)]
mod inventory_tests {
    #[test]
    fn mutation_inventory_rejects_inverted_spans() {
        let inventory = br#"[{
            "file":"lib.rs","function":"add","replacement":"*",
            "span":{"start":{"line":2,"column":1},"end":{"line":1,"column":2}}
        }]"#;
        assert!(matches!(
            super::parse_inventory(inventory),
            Err(super::MutantsParseError::InvalidSpan { .. })
        ));
    }
}

#[cfg(test)]
mod stryker_tests {
    #[test]
    fn maps_every_stryker_status_except_pending() {
        let json = r#"{
            "schemaVersion": "1",
            "thresholds": { "high": 80, "low": 60 },
            "files": {
                "src/lib/math.ts": {
                    "language": "ts",
                    "mutants": [
                        {
                            "id": "1",
                            "mutatorName": "ArithmeticOperator",
                            "replacement": "a - b",
                            "location": {
                                "start": { "line": 4, "column": 10 },
                                "end": { "line": 4, "column": 15 }
                            },
                            "status": "Killed"
                        },
                        {
                            "id": "2",
                            "mutatorName": "ConditionalExpression",
                            "replacement": "true",
                            "location": {
                                "start": { "line": 8, "column": 5 },
                                "end": { "line": 8, "column": 12 }
                            },
                            "status": "Survived"
                        },
                        {
                            "id": "3",
                            "mutatorName": "BooleanLiteral",
                            "replacement": "false",
                            "location": {
                                "start": { "line": 12, "column": 3 },
                                "end": { "line": 12, "column": 7 }
                            },
                            "status": "NoCoverage"
                        },
                        {
                            "id": "4",
                            "mutatorName": "EqualityOperator",
                            "replacement": "!=",
                            "location": {
                                "start": { "line": 16, "column": 1 },
                                "end": { "line": 16, "column": 3 }
                            },
                            "status": "Timeout"
                        },
                        {
                            "id": "5",
                            "mutatorName": "StringLiteral",
                            "replacement": "\"\"",
                            "location": {
                                "start": { "line": 20, "column": 1 },
                                "end": { "line": 20, "column": 5 }
                            },
                            "status": "CompileError"
                        },
                        {
                            "id": "6",
                            "mutatorName": "BlockStatement",
                            "replacement": "{}",
                            "location": {
                                "start": { "line": 24, "column": 1 },
                                "end": { "line": 24, "column": 9 }
                            },
                            "status": "RuntimeError"
                        },
                        {
                            "id": "7",
                            "mutatorName": "BlockStatement",
                            "replacement": "{}",
                            "location": {
                                "start": { "line": 28, "column": 1 },
                                "end": { "line": 28, "column": 9 }
                            },
                            "status": "Ignored"
                        }
                    ]
                }
            }
        }"#;
        let report = super::parse_stryker_report_json(json).unwrap();
        assert_eq!(report.caught, 1);
        assert_eq!(report.missed(), 2);
        assert_eq!(report.timeout, 1);
        assert_eq!(report.unviable, 2);
        assert_eq!(report.total(), 6);
        assert!(!report.baseline_failed);
        assert_eq!(report.missed_mutants[0].file.as_str(), "src/lib/math.ts");
        assert_eq!(report.missed_mutants[0].line(), 8);
        assert_eq!(report.missed_mutants[0].column(), 5);
        assert_eq!(report.missed_mutants[0].replacement, "true");
        assert_eq!(report.missed_mutants[0].genre.as_deref(), Some("ConditionalExpression"));
        assert_eq!(report.missed_mutants[1].line(), 12);
        assert_eq!(report.missed_mutants[1].replacement, "false");
        assert_eq!(report.missed_mutants[1].genre.as_deref(), Some("BooleanLiteral"));
    }

    #[test]
    fn rejects_pending_unknown_status_and_unknown_schema_version() {
        let pending = r#"{
            "schemaVersion": "2.0",
            "files": {
                "src/app.svelte": {
                    "mutants": [{
                        "mutatorName": "BooleanLiteral",
                        "replacement": "false",
                        "location": {
                            "start": { "line": 1, "column": 1 },
                            "end": { "line": 1, "column": 5 }
                        },
                        "status": "Pending"
                    }]
                }
            }
        }"#;
        assert!(matches!(
            super::parse_stryker_report_json(pending),
            Err(super::MutantsParseError::IncompleteRun)
        ));

        let unknown_status = pending.replace("Pending", "MysteryStatus");
        assert!(matches!(
            super::parse_stryker_report_json(&unknown_status),
            Err(super::MutantsParseError::UnknownOutcomeSummary(status))
                if status == "MysteryStatus"
        ));

        for bad_version in ["", "0", "3", "3.0", "1.x", "2.0.0.1"] {
            let report = format!(r#"{{"schemaVersion":"{bad_version}","files":{{}}}}"#);
            assert!(matches!(
                super::parse_stryker_report_json(&report),
                Err(super::MutantsParseError::UnsupportedSchemaVersion(v)) if v == bad_version
            ));
        }
    }

    #[test]
    fn rejects_empty_truncated_oversized_invalid_path_and_inverted_span() {
        assert!(matches!(
            super::parse_stryker_report_json(""),
            Err(super::MutantsParseError::InvalidJson(_))
        ));
        assert!(matches!(
            super::parse_stryker_report_json(
                r#"{"schemaVersion":"1","files":{"src/a.ts":{"mutants":[{"#
            ),
            Err(super::MutantsParseError::InvalidJson(_))
        ));

        let oversized = " ".repeat(super::OUTCOMES_JSON_BYTES_MAX + 1);
        assert!(matches!(
            super::parse_stryker_report_json(&oversized),
            Err(super::MutantsParseError::InputTooLarge { bytes, max })
                if bytes == super::OUTCOMES_JSON_BYTES_MAX + 1
                    && max == super::OUTCOMES_JSON_BYTES_MAX
        ));

        let bad_path = r#"{
            "schemaVersion": "1",
            "files": {
                "../escape.ts": { "mutants": [] }
            }
        }"#;
        assert!(matches!(
            super::parse_stryker_report_json(bad_path),
            Err(super::MutantsParseError::InvalidFilePath(_))
        ));

        let inverted_span = r#"{
            "schemaVersion": "1",
            "files": {
                "src/app.ts": {
                    "mutants": [{
                        "mutatorName": "BooleanLiteral",
                        "replacement": "false",
                        "location": {
                            "start": { "line": 5, "column": 10 },
                            "end": { "line": 4, "column": 1 }
                        },
                        "status": "Killed"
                    }]
                }
            }
        }"#;
        assert!(matches!(
            super::parse_stryker_report_json(inverted_span),
            Err(super::MutantsParseError::InvalidSpan { .. })
        ));
    }

    #[test]
    fn rejects_excessive_empty_file_entries() {
        use std::fmt::Write as _;
        let mut json = String::with_capacity(super::OUTCOMES_MAX * 22);
        json.push_str(r#"{"schemaVersion":"1","files":{"#);
        for index in 0..=super::OUTCOMES_MAX {
            if index > 0 {
                json.push(',');
            }
            write!(&mut json, r#""f{index}":{{"mutants":[]}}"#).unwrap();
        }
        json.push_str("}}");
        assert!(matches!(
            super::parse_stryker_report_json(&json),
            Err(super::MutantsParseError::TooManyOutcomes { count, max })
                if count == super::OUTCOMES_MAX + 1 && max == super::OUTCOMES_MAX
        ));
    }
}
