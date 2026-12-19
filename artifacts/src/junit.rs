pub const JUNIT_XML_BYTES_MAX: usize = 2 * 1024 * 1024;
pub const JUNIT_FILES_PER_JOB_MAX: usize = 16;
pub const JUNIT_TOTAL_BYTES_MAX: usize = 8 * 1024 * 1024;
pub const JUNIT_XML_DEPTH_MAX: usize = 64;
pub const JUNIT_SUITES_MAX: usize = 64;
pub const JUNIT_FAILURES_PER_JOB_MAX: usize = 200;
pub const JUNIT_WARNINGS_MAX: usize = 32;
pub const JUNIT_NAME_BYTES_MAX: usize = 512;
pub const JUNIT_MESSAGE_BYTES_MAX: usize = 1024;
pub const JUNIT_TRACE_BYTES_MAX: usize = 8 * 1024;
pub const JUNIT_ATTRIBUTES_PER_ELEMENT_MAX: usize = 64;

const _: () = assert!(JUNIT_XML_BYTES_MAX > 0);
const _: () = assert!(JUNIT_FILES_PER_JOB_MAX > 0);
const _: () = assert!(JUNIT_TOTAL_BYTES_MAX >= JUNIT_XML_BYTES_MAX);
const _: () = assert!(JUNIT_XML_DEPTH_MAX > 0);
const _: () = assert!(JUNIT_SUITES_MAX > 0);
const _: () = assert!(JUNIT_FAILURES_PER_JOB_MAX > 0);
const _: () = assert!(JUNIT_WARNINGS_MAX > 0);
const _: () = assert!(JUNIT_NAME_BYTES_MAX > 0);
const _: () = assert!(JUNIT_MESSAGE_BYTES_MAX > 0);
const _: () = assert!(JUNIT_TRACE_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JunitFailureKind {
    Failure,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JunitSuiteSummary {
    pub name: String,
    pub passed: u32,
    pub failed: u32,
    pub errored: u32,
    pub skipped: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JunitTestFailure {
    pub suite: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classname: Option<String>,
    pub name: String,
    pub kind: JunitFailureKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<String>,
    #[serde(default)]
    pub trace_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_public_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JunitTestReport {
    pub passed: u32,
    pub failed: u32,
    pub errored: u32,
    pub skipped: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(default)]
    pub suites: Vec<JunitSuiteSummary>,
    #[serde(default)]
    pub failures: Vec<JunitTestFailure>,
    #[serde(default)]
    pub truncated_failures: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl JunitTestReport {
    #[must_use]
    pub const fn total_tests(&self) -> u32 {
        self.passed
            .saturating_add(self.failed)
            .saturating_add(self.errored)
            .saturating_add(self.skipped)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total_tests() == 0
            && self.suites.is_empty()
            && self.failures.is_empty()
            && self.warnings.is_empty()
    }

    pub fn push_warning(&mut self, warning: &str) {
        if self.warnings.len() >= JUNIT_WARNINGS_MAX {
            return;
        }
        let trimmed = truncate_utf8(warning, JUNIT_MESSAGE_BYTES_MAX).0;
        if !self.warnings.iter().any(|existing| existing == &trimmed) {
            self.warnings.push(trimmed);
        }
    }

    pub fn merge_from(&mut self, other: Self) {
        self.passed = self.passed.saturating_add(other.passed);
        self.failed = self.failed.saturating_add(other.failed);
        self.errored = self.errored.saturating_add(other.errored);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.duration_ms = match (self.duration_ms, other.duration_ms) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        for suite in other.suites {
            if self.suites.len() < JUNIT_SUITES_MAX {
                self.suites.push(suite);
            }
        }
        self.truncated_failures = self.truncated_failures.saturating_add(other.truncated_failures);
        for failure in other.failures {
            if self.failures.len() < JUNIT_FAILURES_PER_JOB_MAX {
                self.failures.push(failure);
            } else {
                self.truncated_failures = self.truncated_failures.saturating_add(1);
            }
        }
        for warning in other.warnings {
            self.push_warning(&warning);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JunitParseError {
    TooLarge { bytes: usize, max_bytes: usize },
    InvalidUtf8,
    EntityExpansionDisallowed,
    DepthExceeded { max_depth: usize },
    UnexpectedRoot(String),
    MalformedXml(String),
}

impl std::fmt::Display for JunitParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max_bytes } => {
                write!(f, "JUnit XML size {bytes} bytes exceeds maximum {max_bytes} bytes")
            },
            Self::InvalidUtf8 => f.write_str("JUnit XML is not valid UTF-8"),
            Self::EntityExpansionDisallowed => {
                f.write_str("JUnit XML DOCTYPE and ENTITY declarations are not allowed")
            },
            Self::DepthExceeded { max_depth } => {
                write!(f, "JUnit XML nesting exceeds maximum depth of {max_depth}")
            },
            Self::UnexpectedRoot(tag) => {
                write!(f, "expected JUnit root element <testsuites> or <testsuite>, got <{tag}>")
            },
            Self::MalformedXml(reason) => write!(f, "malformed JUnit XML: {reason}"),
        }
    }
}

impl std::error::Error for JunitParseError {}

pub fn parse_junit_xml(
    bytes: &[u8],
    artifact_public_id: Option<&str>,
) -> Result<JunitTestReport, JunitParseError> {
    if bytes.len() > JUNIT_XML_BYTES_MAX {
        return Err(JunitParseError::TooLarge {
            bytes: bytes.len(),
            max_bytes: JUNIT_XML_BYTES_MAX,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| JunitParseError::InvalidUtf8)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if contains_disallowed_declaration(text) {
        return Err(JunitParseError::EntityExpansionDisallowed);
    }

    let mut parser = XmlParser::new(text, artifact_public_id);
    parser.parse()
}

fn contains_disallowed_declaration(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index + 9 <= bytes.len() {
        if bytes[index] == b'<' && bytes[index + 1] == b'!' {
            if bytes[index..].starts_with(b"<![CDATA[") {
                if let Some(end) = find_subslice(&bytes[index + 9..], b"]]>") {
                    index += 9 + end + 3;
                    continue;
                }
                return false;
            }
            if bytes[index..].starts_with(b"<!--") {
                if let Some(end) = find_subslice(&bytes[index + 4..], b"-->") {
                    index += 4 + end + 3;
                    continue;
                }
                return false;
            }
            let tail = &bytes[index + 2..];
            if starts_with_ignore_ascii_case(tail, b"DOCTYPE")
                || starts_with_ignore_ascii_case(tail, b"ENTITY")
            {
                return true;
            }
        }
        index += 1;
    }
    false
}

fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    if haystack.len() < needle.len() {
        return false;
    }
    haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}

#[derive(Debug)]
struct SuiteBuilder {
    name: String,
    attr_tests: Option<u32>,
    attr_failures: Option<u32>,
    attr_errors: Option<u32>,
    attr_skipped: Option<u32>,
    duration_ms: Option<u32>,
    observed_passed: u32,
    observed_failed: u32,
    observed_errored: u32,
    observed_skipped: u32,
    saw_testcase: bool,
    child_duration_ms: u32,
    saw_child_duration: bool,
}

impl SuiteBuilder {
    fn finish(self) -> JunitSuiteSummary {
        let (passed, failed, errored, skipped) = if self.saw_testcase {
            (
                self.observed_passed,
                self.observed_failed,
                self.observed_errored,
                self.observed_skipped,
            )
        } else {
            let failed = self.attr_failures.unwrap_or(0);
            let errored = self.attr_errors.unwrap_or(0);
            let skipped = self.attr_skipped.unwrap_or(0);
            let total = self.attr_tests.unwrap_or(0);
            let non_passed = failed.saturating_add(errored).saturating_add(skipped);
            let passed = total.saturating_sub(non_passed);
            (passed, failed, errored, skipped)
        };
        let duration_ms =
            self.duration_ms.or_else(|| self.saw_child_duration.then_some(self.child_duration_ms));
        JunitSuiteSummary { name: self.name, passed, failed, errored, skipped, duration_ms }
    }
}

#[derive(Debug)]
struct TestcaseBuilder {
    name: String,
    classname: Option<String>,
    duration_ms: Option<u32>,
    outcome: TestcaseOutcome,
}

#[derive(Debug)]
enum TestcaseOutcome {
    Passed,
    Skipped,
    Failed(FailureCapture),
}

#[derive(Debug)]
struct FailureCapture {
    kind: JunitFailureKind,
    message: Option<String>,
    trace: String,
    trace_truncated: bool,
}

#[derive(Debug)]
enum StackFrame {
    Testsuites,
    Testsuite(SuiteBuilder),
    Testcase(TestcaseBuilder),
    FailureNode(FailureCapture),
    SkippedNode,
    Other,
}

struct XmlParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    artifact_public_id: Option<&'a str>,
    stack: Vec<(String, StackFrame)>,
    report: JunitTestReport,
    saw_root: bool,
    root_duration_ms: Option<u32>,
}

impl<'a> XmlParser<'a> {
    fn new(input: &'a str, artifact_public_id: Option<&'a str>) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
            artifact_public_id,
            stack: Vec::new(),
            report: JunitTestReport::default(),
            saw_root: false,
            root_duration_ms: None,
        }
    }

    fn parse(&mut self) -> Result<JunitTestReport, JunitParseError> {
        loop {
            self.skip_ws_outside_capture();
            if self.pos >= self.bytes.len() {
                break;
            }
            if self.bytes[self.pos] == b'<' {
                self.parse_markup()?;
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'<' {
                    self.pos += 1;
                }
                let raw = &self.input[start..self.pos];
                if self.is_capturing_failure() {
                    let decoded = decode_xml_entities(raw)?;
                    self.append_failure_trace(&decoded);
                } else if !self.saw_root && !raw.trim().is_empty() {
                    return Err(JunitParseError::MalformedXml(
                        "unexpected character data outside root element".to_owned(),
                    ));
                }
            }
        }
        if !self.saw_root {
            return Err(JunitParseError::MalformedXml("empty JUnit XML document".to_owned()));
        }
        if let Some((tag, _)) = self.stack.last() {
            return Err(JunitParseError::MalformedXml(format!("unclosed element <{tag}>")));
        }
        if self.report.duration_ms.is_none() {
            self.report.duration_ms = self.root_duration_ms;
        }
        Ok(std::mem::take(&mut self.report))
    }

    fn skip_ws_outside_capture(&mut self) {
        if self.is_capturing_failure() {
            return;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn is_capturing_failure(&self) -> bool {
        matches!(self.stack.last(), Some((_, StackFrame::FailureNode(_))))
    }

    fn append_failure_trace(&mut self, text: &str) {
        let Some((_, StackFrame::FailureNode(capture))) = self.stack.last_mut() else {
            return;
        };
        append_bounded_utf8(
            &mut capture.trace,
            text,
            JUNIT_TRACE_BYTES_MAX,
            &mut capture.trace_truncated,
        );
    }

    fn parse_markup(&mut self) -> Result<(), JunitParseError> {
        let rest = &self.bytes[self.pos..];
        if rest.starts_with(b"<?") {
            let Some(end) = find_subslice(&rest[2..], b"?>") else {
                return Err(JunitParseError::MalformedXml(
                    "unterminated processing instruction".to_owned(),
                ));
            };
            self.pos += 2 + end + 2;
            return Ok(());
        }
        if rest.starts_with(b"<!--") {
            let Some(end) = find_subslice(&rest[4..], b"-->") else {
                return Err(JunitParseError::MalformedXml("unterminated XML comment".to_owned()));
            };
            self.pos += 4 + end + 3;
            return Ok(());
        }
        if rest.starts_with(b"<![CDATA[") {
            let Some(end) = find_subslice(&rest[9..], b"]]>") else {
                return Err(JunitParseError::MalformedXml("unterminated CDATA section".to_owned()));
            };
            let content = &self.input[self.pos + 9..self.pos + 9 + end];
            if self.is_capturing_failure() {
                self.append_failure_trace(content);
            }
            self.pos += 9 + end + 3;
            return Ok(());
        }
        if rest.starts_with(b"<!") {
            return Err(JunitParseError::EntityExpansionDisallowed);
        }
        if rest.starts_with(b"</") {
            return self.parse_end_tag();
        }
        self.parse_start_tag()
    }

    fn parse_end_tag(&mut self) -> Result<(), JunitParseError> {
        self.pos += 2;
        let name = self.read_name()?;
        self.skip_ascii_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'>' {
            return Err(JunitParseError::MalformedXml(format!("expected '>' closing </{name}>")));
        }
        self.pos += 1;
        let Some((open_name, frame)) = self.stack.pop() else {
            return Err(JunitParseError::MalformedXml(format!("unexpected closing tag </{name}>")));
        };
        if open_name != name {
            return Err(JunitParseError::MalformedXml(format!(
                "mismatched closing tag </{name}> for <{open_name}>"
            )));
        }
        self.finish_frame(frame);
        Ok(())
    }

    fn parse_start_tag(&mut self) -> Result<(), JunitParseError> {
        self.pos += 1;
        let name = self.read_name()?.to_owned();
        let mut attrs = Vec::new();
        let self_closing;
        loop {
            self.skip_ascii_ws();
            if self.pos >= self.bytes.len() {
                return Err(JunitParseError::MalformedXml(format!(
                    "unterminated start tag <{name}>"
                )));
            }
            if self.bytes[self.pos] == b'>' {
                self.pos += 1;
                self_closing = false;
                break;
            }
            if self.bytes[self.pos] == b'/' {
                if self.pos + 1 >= self.bytes.len() || self.bytes[self.pos + 1] != b'>' {
                    return Err(JunitParseError::MalformedXml(format!(
                        "malformed self-closing tag <{name}/>"
                    )));
                }
                self.pos += 2;
                self_closing = true;
                break;
            }
            if attrs.len() >= JUNIT_ATTRIBUTES_PER_ELEMENT_MAX {
                return Err(JunitParseError::MalformedXml(format!(
                    "element <{name}> exceeds maximum attribute count"
                )));
            }
            let attr_name = self.read_name()?.to_owned();
            self.skip_ascii_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'=' {
                return Err(JunitParseError::MalformedXml(format!(
                    "expected '=' after attribute {attr_name}"
                )));
            }
            self.pos += 1;
            self.skip_ascii_ws();
            let value = self.read_attr_value()?;
            attrs.push((attr_name, value));
        }

        if self.stack.is_empty() {
            if self.saw_root {
                return Err(JunitParseError::MalformedXml(
                    "multiple root elements in JUnit XML".to_owned(),
                ));
            }
            if name != "testsuites" && name != "testsuite" {
                return Err(JunitParseError::UnexpectedRoot(name));
            }
            self.saw_root = true;
        }
        if self.stack.len() >= JUNIT_XML_DEPTH_MAX {
            return Err(JunitParseError::DepthExceeded { max_depth: JUNIT_XML_DEPTH_MAX });
        }

        let frame = self.open_frame(&name, &attrs);
        if self_closing {
            self.finish_frame(frame);
        } else {
            self.stack.push((name, frame));
        }
        Ok(())
    }

    fn open_frame(&mut self, tag: &str, attrs: &[(String, String)]) -> StackFrame {
        match tag {
            "testsuites" => {
                if self.root_duration_ms.is_none() {
                    self.root_duration_ms = attr(attrs, "time").and_then(parse_seconds_to_ms);
                }
                StackFrame::Testsuites
            },
            "testsuite" => {
                let raw_name = attr(attrs, "name").unwrap_or("default").trim();
                let name = if raw_name.is_empty() {
                    "default".to_owned()
                } else {
                    truncate_utf8(raw_name, JUNIT_NAME_BYTES_MAX).0
                };
                StackFrame::Testsuite(SuiteBuilder {
                    name,
                    attr_tests: attr(attrs, "tests").and_then(parse_u32),
                    attr_failures: attr(attrs, "failures").and_then(parse_u32),
                    attr_errors: attr(attrs, "errors").and_then(parse_u32),
                    attr_skipped: attr(attrs, "skipped")
                        .or_else(|| attr(attrs, "disabled"))
                        .and_then(parse_u32),
                    duration_ms: attr(attrs, "time").and_then(parse_seconds_to_ms),
                    observed_passed: 0,
                    observed_failed: 0,
                    observed_errored: 0,
                    observed_skipped: 0,
                    saw_testcase: false,
                    child_duration_ms: 0,
                    saw_child_duration: false,
                })
            },
            "testcase" => {
                let raw_name = attr(attrs, "name").unwrap_or("unnamed test").trim();
                let name = if raw_name.is_empty() {
                    "unnamed test".to_owned()
                } else {
                    truncate_utf8(raw_name, JUNIT_NAME_BYTES_MAX).0
                };
                let classname = attr(attrs, "classname")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(|value| truncate_utf8(value, JUNIT_NAME_BYTES_MAX).0);
                let duration_ms = attr(attrs, "time").and_then(parse_seconds_to_ms);
                StackFrame::Testcase(TestcaseBuilder {
                    name,
                    classname,
                    duration_ms,
                    outcome: TestcaseOutcome::Passed,
                })
            },
            "failure" | "error" => {
                if matches!(self.stack.last(), Some((_, StackFrame::Testcase(_)))) {
                    let kind = if tag == "error" {
                        JunitFailureKind::Error
                    } else {
                        JunitFailureKind::Failure
                    };
                    let message = attr(attrs, "message")
                        .or_else(|| attr(attrs, "type"))
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(|value| truncate_utf8(value, JUNIT_MESSAGE_BYTES_MAX).0);
                    StackFrame::FailureNode(FailureCapture {
                        kind,
                        message,
                        trace: String::new(),
                        trace_truncated: false,
                    })
                } else {
                    StackFrame::Other
                }
            },
            "skipped" => {
                if matches!(self.stack.last(), Some((_, StackFrame::Testcase(_)))) {
                    StackFrame::SkippedNode
                } else {
                    StackFrame::Other
                }
            },
            _ => StackFrame::Other,
        }
    }

    fn finish_frame(&mut self, frame: StackFrame) {
        match frame {
            StackFrame::Testsuites | StackFrame::Other => {},
            StackFrame::SkippedNode => {
                if let Some((_, StackFrame::Testcase(testcase))) = self.stack.last_mut()
                    && matches!(testcase.outcome, TestcaseOutcome::Passed)
                {
                    testcase.outcome = TestcaseOutcome::Skipped;
                }
            },
            StackFrame::FailureNode(capture) => {
                if let Some((_, StackFrame::Testcase(testcase))) = self.stack.last_mut() {
                    testcase.outcome = TestcaseOutcome::Failed(capture);
                }
            },
            StackFrame::Testcase(testcase) => {
                let suite_name = self.nearest_suite_name();
                if let Some(suite) = self.nearest_suite_mut() {
                    suite.saw_testcase = true;
                    if let Some(ms) = testcase.duration_ms {
                        suite.child_duration_ms = suite.child_duration_ms.saturating_add(ms);
                        suite.saw_child_duration = true;
                    }
                    match testcase.outcome {
                        TestcaseOutcome::Passed => {
                            suite.observed_passed = suite.observed_passed.saturating_add(1);
                        },
                        TestcaseOutcome::Skipped => {
                            suite.observed_skipped = suite.observed_skipped.saturating_add(1);
                        },
                        TestcaseOutcome::Failed(FailureCapture {
                            kind,
                            message,
                            trace,
                            trace_truncated,
                        }) => {
                            match kind {
                                JunitFailureKind::Failure => {
                                    suite.observed_failed = suite.observed_failed.saturating_add(1);
                                },
                                JunitFailureKind::Error => {
                                    suite.observed_errored =
                                        suite.observed_errored.saturating_add(1);
                                },
                            }
                            let trimmed_trace = trace.trim();
                            let trace_opt =
                                (!trimmed_trace.is_empty()).then(|| trimmed_trace.to_owned());
                            if self.report.failures.len() < JUNIT_FAILURES_PER_JOB_MAX {
                                self.report.failures.push(JunitTestFailure {
                                    suite: suite_name,
                                    classname: testcase.classname,
                                    name: testcase.name,
                                    kind,
                                    duration_ms: testcase.duration_ms,
                                    message,
                                    trace: trace_opt,
                                    trace_truncated,
                                    artifact_public_id: self
                                        .artifact_public_id
                                        .map(ToOwned::to_owned),
                                });
                            } else {
                                self.report.truncated_failures =
                                    self.report.truncated_failures.saturating_add(1);
                            }
                        },
                    }
                }
            },
            StackFrame::Testsuite(suite_builder) => {
                let summary = suite_builder.finish();
                let suite_total = summary
                    .passed
                    .saturating_add(summary.failed)
                    .saturating_add(summary.errored)
                    .saturating_add(summary.skipped);
                let is_empty_wrapper =
                    suite_total == 0 && !self.report.suites.is_empty() && self.stack.is_empty();
                if !is_empty_wrapper {
                    self.report.passed = self.report.passed.saturating_add(summary.passed);
                    self.report.failed = self.report.failed.saturating_add(summary.failed);
                    self.report.errored = self.report.errored.saturating_add(summary.errored);
                    self.report.skipped = self.report.skipped.saturating_add(summary.skipped);
                    if let Some(ms) = summary.duration_ms {
                        self.report.duration_ms =
                            Some(self.report.duration_ms.unwrap_or(0).saturating_add(ms));
                    }
                    if self.report.suites.len() < JUNIT_SUITES_MAX {
                        self.report.suites.push(summary);
                    }
                }
            },
        }
    }

    fn nearest_suite_name(&self) -> String {
        for (_, frame) in self.stack.iter().rev() {
            if let StackFrame::Testsuite(suite) = frame {
                return suite.name.clone();
            }
        }
        "default".to_owned()
    }

    fn nearest_suite_mut(&mut self) -> Option<&mut SuiteBuilder> {
        for (_, frame) in self.stack.iter_mut().rev() {
            if let StackFrame::Testsuite(suite) = frame {
                return Some(suite);
            }
        }
        None
    }

    fn skip_ascii_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn read_name(&mut self) -> Result<&'a str, JunitParseError> {
        let start = self.pos;
        while self.pos < self.bytes.len() && is_name_byte(self.bytes[self.pos]) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(JunitParseError::MalformedXml("expected XML identifier".to_owned()));
        }
        Ok(&self.input[start..self.pos])
    }

    fn read_attr_value(&mut self) -> Result<String, JunitParseError> {
        if self.pos >= self.bytes.len() {
            return Err(JunitParseError::MalformedXml(
                "expected quoted attribute value".to_owned(),
            ));
        }
        let quote = self.bytes[self.pos];
        if quote != b'"' && quote != b'\'' {
            return Err(JunitParseError::MalformedXml("attribute value must be quoted".to_owned()));
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != quote {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err(JunitParseError::MalformedXml("unterminated attribute value".to_owned()));
        }
        let raw = &self.input[start..self.pos];
        self.pos += 1;
        decode_xml_entities(raw)
    }
}

const fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b':' | b'.')
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn parse_u32(raw: &str) -> Option<u32> {
    raw.trim().parse::<u32>().ok()
}

fn parse_seconds_to_ms(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let (whole_str, frac_str) = match trimmed.split_once('.') {
        Some((w, f)) => (w, f),
        None => (trimmed, ""),
    };
    let whole_secs: u64 = if whole_str.is_empty() { 0 } else { whole_str.parse().ok()? };
    let mut frac_ms: u64 = 0;
    let mut digits = frac_str.bytes();
    for factor in [100_u64, 10, 1] {
        if let Some(byte) = digits.next() {
            if !byte.is_ascii_digit() {
                return None;
            }
            frac_ms += u64::from(byte - b'0') * factor;
        }
    }
    for byte in digits {
        if !byte.is_ascii_digit() {
            return None;
        }
    }
    let total_ms = whole_secs.saturating_mul(1000).saturating_add(frac_ms);
    Some(u32::try_from(total_ms).unwrap_or(u32::MAX))
}

fn decode_xml_entities(raw: &str) -> Result<String, JunitParseError> {
    if !raw.contains('&') {
        return Ok(raw.to_owned());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let Some(semi) = after_amp.find(';') else {
            return Err(JunitParseError::MalformedXml("unterminated XML entity".to_owned()));
        };
        let entity = &after_amp[..semi];
        match entity {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            numeric if numeric.starts_with('#') => {
                let code = if let Some(hex) =
                    numeric.strip_prefix("#x").or_else(|| numeric.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16)
                } else {
                    numeric[1..].parse::<u32>()
                }
                .map_err(|_| {
                    JunitParseError::MalformedXml(format!("invalid character reference &{entity};"))
                })?;
                let ch = char::from_u32(code).ok_or_else(|| {
                    JunitParseError::MalformedXml(format!("invalid Unicode code point &{entity};"))
                })?;
                out.push(ch);
            },
            _ => {
                return Err(JunitParseError::EntityExpansionDisallowed);
            },
        }
        rest = &after_amp[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn truncate_utf8(value: &str, max_bytes: usize) -> (String, bool) {
    if value.len() <= max_bytes {
        return (value.to_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    (value[..end].to_owned(), true)
}

fn append_bounded_utf8(target: &mut String, chunk: &str, max_bytes: usize, truncated: &mut bool) {
    if target.len() >= max_bytes {
        if !chunk.trim().is_empty() {
            *truncated = true;
        }
        return;
    }
    let remaining = max_bytes - target.len();
    if chunk.len() <= remaining {
        target.push_str(chunk);
        return;
    }
    let mut end = remaining;
    while end > 0 && !chunk.is_char_boundary(end) {
        end -= 1;
    }
    target.push_str(&chunk[..end]);
    *truncated = true;
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_cargo_nextest_junit_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="3" failures="1" errors="0" time="1.250">
  <testsuite name="garimpo::unit" tests="3" failures="1" errors="0" skipped="1" time="1.250">
    <testcase name="auth::accepts_valid_token" classname="garimpo::unit" time="0.012"/>
    <testcase name="auth::rejects_expired_token" classname="garimpo::unit" time="0.450">
      <failure message="assertion `left == right` failed" type="test failure">
thread 'auth::rejects_expired_token' panicked at src/auth.rs:42:9:
  left: 200
 right: 401</failure>
    </testcase>
    <testcase name="auth::slow_ignored" classname="garimpo::unit" time="0.000">
      <skipped message="ignored"/>
    </testcase>
  </testsuite>
</testsuites>"#;

        let report = crate::junit::parse_junit_xml(xml.as_bytes(), Some("art-123")).unwrap();
        assert_eq!(report.passed, 1);
        assert_eq!(report.failed, 1);
        assert_eq!(report.errored, 0);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.duration_ms, Some(1250));
        assert_eq!(report.suites.len(), 1);
        assert_eq!(report.failures.len(), 1);
        let failure = &report.failures[0];
        assert_eq!(failure.suite, "garimpo::unit");
        assert_eq!(failure.classname.as_deref(), Some("garimpo::unit"));
        assert_eq!(failure.name, "auth::rejects_expired_token");
        assert_eq!(failure.kind, crate::junit::JunitFailureKind::Failure);
        assert_eq!(failure.duration_ms, Some(450));
        assert_eq!(failure.message.as_deref(), Some("assertion `left == right` failed"));
        assert!(failure.trace.as_deref().unwrap().contains("right: 401"));
        assert!(!failure.trace_truncated);
        assert_eq!(failure.artifact_public_id.as_deref(), Some("art-123"));
    }

    #[test]
    fn parses_pytest_and_jest_with_errors_cdata_and_entities() {
        let pytest_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<testsuite name="pytest" errors="1" failures="1" skipped="0" tests="3" time="0.802">
  <testcase classname="tests.test_api" name="test_health" time="0.010"/>
  <testcase classname="tests.test_api" name="test_timeout" time="0.500">
    <error message="RuntimeError: connection &amp; reset"><![CDATA[
Traceback (most recent call last):
  File "test_api.py", line 18
RuntimeError: <boom>]]></error>
  </testcase>
  <testcase classname="tests.test_api" name="test_status" time="0.292">
    <failure message="assert 500 == 200">E   assert 500 == 200 &lt;expected&gt;</failure>
  </testcase>
</testsuite>"#;

        let report = crate::junit::parse_junit_xml(pytest_xml.as_bytes(), None).unwrap();
        assert_eq!(report.passed, 1);
        assert_eq!(report.failed, 1);
        assert_eq!(report.errored, 1);
        assert_eq!(report.skipped, 0);
        assert_eq!(report.duration_ms, Some(802));
        assert_eq!(report.failures.len(), 2);
        assert_eq!(report.failures[0].kind, crate::junit::JunitFailureKind::Error);
        assert_eq!(report.failures[0].message.as_deref(), Some("RuntimeError: connection & reset"));
        assert!(report.failures[0].trace.as_deref().unwrap().contains("<boom>"));
        assert_eq!(report.failures[1].kind, crate::junit::JunitFailureKind::Failure);
        assert!(report.failures[1].trace.as_deref().unwrap().contains("<expected>"));
    }

    #[test]
    fn truncates_oversized_trace_cleanly() {
        let long_trace = "x".repeat(crate::junit::JUNIT_TRACE_BYTES_MAX + 512);
        let xml = format!(
            "<testsuite name=\"jest\"><testcase name=\"renders\"><failure \
             message=\"boom\">{long_trace}</failure></testcase></testsuite>"
        );
        let report = crate::junit::parse_junit_xml(xml.as_bytes(), None).unwrap();
        assert_eq!(report.failures.len(), 1);
        assert!(report.failures[0].trace_truncated);
        assert_eq!(
            report.failures[0].trace.as_deref().unwrap().len(),
            crate::junit::JUNIT_TRACE_BYTES_MAX
        );
    }

    #[test]
    fn rejects_doctype_and_entity_expansion() {
        let xxe = r#"<?xml version="1.0"?>
<!DOCTYPE foo [ <!ENTITY lol "lol"> ]>
<testsuite name="x"><testcase name="a"/></testsuite>"#;
        assert_eq!(
            crate::junit::parse_junit_xml(xxe.as_bytes(), None),
            Err(crate::junit::JunitParseError::EntityExpansionDisallowed)
        );

        let custom_entity = concat!(
            "<testsuite name=\"x\"><testcase name=\"a\">",
            "<failure>&custom;</failure></testcase></testsuite>"
        );
        assert_eq!(
            crate::junit::parse_junit_xml(custom_entity.as_bytes(), None),
            Err(crate::junit::JunitParseError::EntityExpansionDisallowed)
        );
    }

    #[test]
    fn rejects_malformed_and_unexpected_root_xml() {
        assert!(matches!(
            crate::junit::parse_junit_xml(b"<html><body>nope</body></html>", None),
            Err(crate::junit::JunitParseError::UnexpectedRoot(_))
        ));
        assert!(matches!(
            crate::junit::parse_junit_xml(b"<testsuite name=\"a\"><testcase name=\"b\">", None),
            Err(crate::junit::JunitParseError::MalformedXml(_))
        ));
    }

    #[test]
    fn merges_multiple_reports_and_caps_failures() {
        let mut combined = crate::junit::JunitTestReport::default();
        let xml_a = concat!(
            "<testsuite name=\"a\" time=\"0.100\"><testcase name=\"t1\"/>",
            "<testcase name=\"t2\"><failure message=\"f1\"/></testcase></testsuite>"
        );
        let a = crate::junit::parse_junit_xml(xml_a.as_bytes(), None).unwrap();
        let xml_b = concat!(
            "<testsuite name=\"b\" time=\"0.250\">",
            "<testcase name=\"t3\"><error message=\"e1\"/></testcase></testsuite>"
        );
        let b = crate::junit::parse_junit_xml(xml_b.as_bytes(), None).unwrap();
        combined.merge_from(a);
        combined.merge_from(b);
        assert_eq!(combined.passed, 1);
        assert_eq!(combined.failed, 1);
        assert_eq!(combined.errored, 1);
        assert_eq!(combined.duration_ms, Some(350));
        assert_eq!(combined.suites.len(), 2);
        assert_eq!(combined.failures.len(), 2);
    }
}
