pub const LABEL: &str = "garimpo-insight";

struct Writer {
    is_public: bool,
    clean: fn(&str) -> String,
}

impl Writer {
    fn new(is_public: bool) -> Self {
        let clean = if is_public { sentinel::redact::mask_personal } else { str::to_owned };
        Self { is_public, clean }
    }

    fn quiet(&self, text: &str) -> String {
        crate::loops::brief::quiet(&(self.clean)(text))
    }

    fn signal(&self, cited: &database::queries::analyses::Evidence) -> String {
        let series = cited
            .series
            .as_ref()
            .filter(|series| !matches!(series.as_str(), "" | "{}"))
            .map_or_default(|series| {
                format!(" of {}", sentinel::render::code(&(self.clean)(series)))
            });
        let query = match cited.kind {
            database::types::observability::ProjectProbeKind::Logs => {
                "the log query is in garimpo, as it can quote a log line".to_owned()
            },
            database::types::observability::ProjectProbeKind::Metrics
            | database::types::observability::ProjectProbeKind::Traces => {
                sentinel::render::code(&(self.clean)(&cited.query))
            },
        };
        format!(
            "- {}{series} was {} from {} to {}:\n  {query}",
            cited.measure.label(),
            cited.observed_value,
            sentinel::render::when(cited.window_start),
            sentinel::render::when(cited.window_end),
        )
    }

    fn evidence(&self, cited: &database::queries::analyses::CitedInsight) -> String {
        let mut lines: Vec<String> =
            cited.evidence.iter().map(|evidence| self.signal(evidence)).collect();
        if self.is_public && !cited.database_evidence.is_empty() {
            lines.push(
                "- numbers from the project's database, which stay in garimpo as this repository \
                 is public"
                    .to_owned(),
            );
        } else {
            lines.extend(cited.database_evidence.iter().map(|evidence| {
                format!(
                    "- {} was {}, read {}:\n  {}",
                    evidence
                        .column_name
                        .as_ref()
                        .map_or("the number of rows", |column| column.as_str()),
                    evidence.observed_value,
                    sentinel::render::when(evidence.asked_at),
                    sentinel::render::code(evidence.query.as_str())
                )
            }));
        }
        lines.join("\n")
    }
}

#[must_use]
pub fn is_public(detail: &database::queries::reviews::Detail) -> bool {
    detail.repository.visibility == database::types::ProjectVisibility::Public
}

#[must_use]
pub fn draft(
    detail: &database::queries::reviews::Detail,
    chosen: Option<usize>,
) -> crate::loops::brief::Draft {
    let insight = detail.insight();
    let writer = Writer::new(is_public(detail));
    let mut body = String::new();
    crate::loops::brief::section(&mut body, "What is happening", &writer.quiet(&insight.summary));
    if let Some(importance) = &insight.importance {
        crate::loops::brief::section(&mut body, "Why it matters", &writer.quiet(importance));
    }
    crate::loops::brief::section(&mut body, "Evidence", &writer.evidence(&detail.cited));
    match chosen {
        None => {
            crate::loops::brief::section(&mut body, "What to do", &writer.quiet(&insight.action));
        },
        Some(chosen) => {
            let option = &detail.options[chosen];
            let plan = crate::loops::brief::plan(option, writer.clean);
            crate::loops::brief::section(&mut body, "What to do", &plan);
            crate::loops::brief::section(&mut body, "Brief", &writer.quiet(&option.brief));
            let others = crate::loops::brief::not_taken(&detail.options, chosen, writer.clean);
            crate::loops::brief::section(&mut body, "Options not taken", &others);
        },
    }
    crate::loops::brief::section(&mut body, "Who says so", &author(detail));
    let title = crate::loops::brief::titled(&(writer.clean)(insight.title.as_str()));
    crate::loops::brief::Draft { title, body }
}

fn author(detail: &database::queries::reviews::Detail) -> String {
    let insight = detail.insight();
    let harness = detail.author.harness.as_ref().map_or("an agent", |harness| harness.as_str());
    let model = detail
        .author
        .model
        .as_ref()
        .map_or_default(|model| format!(" with {}", sentinel::render::code(model.as_str())));
    let confidence = insight
        .confidence
        .map_or_default(|confidence| format!(" Its confidence is {}.", confidence.label()));
    format!(
        "{harness}{model} wrote this {}. garimpo ran the cited queries again and got the same \
         values.{confidence}",
        sentinel::render::when(insight.created_at)
    )
}

#[must_use]
pub fn footer(
    insight: database::types::Uuidv7,
    project: &database::types::ProjectSlug,
    base_url: Option<&str>,
) -> String {
    let (id, project) = (*insight, project.as_str());
    let origin =
        base_url.and_then(|raw| sentinel::config::ConsoleUrl::parse(raw).ok()).map_or_else(
            || format!("Filed by a person from garimpo insight `{id}`."),
            |console| {
                format!(
                    "Filed by a person from [a garimpo insight]({}).",
                    console.insight(project, id)
                )
            },
        );
    format!("---\n\n{origin}\n\n<!-- garimpo-insight: {id} -->")
}
