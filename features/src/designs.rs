pub const LIST_MAX: usize = 16;
pub const FINDINGS_MAX: usize = 40;
pub const JSON_BYTES_MAX: usize = 131_072;

const TEXT_BYTES_MAX: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    pub value: String,
    pub uses: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct System {
    pub colors: Vec<Token>,
    pub fonts: Vec<Token>,
    pub type_sizes: Vec<Token>,
    pub spacing: Vec<Token>,
    pub radii: Vec<Token>,
    pub components: Vec<Token>,
    pub inconsistencies: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Contrast,
    Labels,
    FocusOrder,
}

impl Check {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Contrast => "contrast",
            Self::Labels => "labels",
            Self::FocusOrder => "focus order",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Viewport {
    Desktop,
    Mobile,
}

impl From<Viewport> for database::types::design::DesignViewport {
    fn from(viewport: Viewport) -> Self {
        match viewport {
            Viewport::Desktop => Self::Desktop,
            Viewport::Mobile => Self::Mobile,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub check: Check,
    pub blocks: bool,
    pub viewport: Viewport,
    pub element: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid(&'static str);

impl std::fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Invalid {}

pub(crate) fn tidy(text: &str) -> String {
    let mut text: String = sentinel::redact::redact(text.trim())
        .text
        .chars()
        .map(|found| if found.is_control() { ' ' } else { found })
        .collect();
    text.truncate(text.floor_char_boundary(TEXT_BYTES_MAX));
    text
}

fn tidy_tokens(tokens: &mut Vec<Token>) {
    tokens.truncate(LIST_MAX);
    let mut seen = std::collections::BTreeSet::new();
    tokens.retain_mut(|token| {
        token.value = tidy(&token.value);
        seen.insert(token.value.clone())
    });
    assert!(tokens.len() <= LIST_MAX);
}

impl System {
    pub fn parse(json: &str) -> Result<Self, Invalid> {
        if json.len() > JSON_BYTES_MAX {
            return Err(Invalid("the facts of a page are over 128 KiB"));
        }
        let mut system: Self = serde_json::from_str(json)
            .map_err(|_| Invalid("the facts of a page don't have the expected fields"))?;
        for tokens in [
            &mut system.colors,
            &mut system.fonts,
            &mut system.type_sizes,
            &mut system.spacing,
            &mut system.radii,
            &mut system.components,
        ] {
            tidy_tokens(tokens);
        }
        system.inconsistencies.truncate(LIST_MAX);
        for text in &mut system.inconsistencies {
            *text = tidy(text);
        }
        Ok(system)
    }

    #[must_use]
    pub fn stored(value: &serde_json::Value) -> Self {
        serde_json::from_value(value.clone())
            .unwrap_or_else(|error| unreachable!("garimpo stored this design system: {error}"))
    }

    #[must_use]
    pub fn json(&self) -> serde_json::Value {
        serde_json::to_value(self)
            .unwrap_or_else(|error| unreachable!("lists of text are JSON: {error}"))
    }

    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (name, tokens) in [
            ("Colors", &self.colors),
            ("Fonts", &self.fonts),
            ("Type sizes", &self.type_sizes),
            ("Spacing", &self.spacing),
            ("Corner radii", &self.radii),
        ] {
            if tokens.is_empty() {
                continue;
            }
            let values: Vec<String> =
                tokens.iter().map(|token| format!("{} ({}x)", token.value, token.uses)).collect();
            crate::designs::add(&mut out, format_args!("{name}: {}\n", values.join(", ")));
        }
        let lists = [
            ("Components", self.components.iter().map(|token| token.value.as_str()).collect()),
            (
                "Inconsistencies",
                self.inconsistencies.iter().map(String::as_str).collect::<Vec<&str>>(),
            ),
        ];
        for (name, lines) in lists {
            if lines.is_empty() {
                continue;
            }
            crate::designs::add(&mut out, format_args!("{name}:\n"));
            for line in lines {
                crate::designs::add(&mut out, format_args!("- {line}\n"));
            }
        }
        out
    }
}

fn percent(permille: i16) -> i16 {
    permille / 10
}

pub(crate) fn place(region: Option<database::types::design::Region>) -> String {
    region.map_or_else(
        || "the whole screen".to_owned(),
        |region| {
            format!(
                "from {}% left and {}% down, {}% wide and {}% high",
                percent(*region.left()),
                percent(*region.top()),
                percent(*region.width()),
                percent(*region.height())
            )
        },
    )
}

pub(crate) fn add(out: &mut String, text: std::fmt::Arguments<'_>) {
    std::fmt::Write::write_fmt(out, text)
        .unwrap_or_else(|_| unreachable!("a string takes any text"));
}

pub fn parse_findings(json: &str) -> Result<Vec<Finding>, Invalid> {
    if json.len() > JSON_BYTES_MAX {
        return Err(Invalid("the findings of a variant are over 128 KiB"));
    }
    let mut findings: Vec<Finding> = serde_json::from_str(json)
        .map_err(|_| Invalid("the findings of a variant don't have the expected fields"))?;
    findings.sort_by_key(|finding| !finding.blocks);
    findings.truncate(FINDINGS_MAX);
    for finding in &mut findings {
        finding.element = tidy(&finding.element);
        finding.detail = tidy(&finding.detail);
    }
    Ok(findings)
}

#[must_use]
pub fn stored_findings(value: &serde_json::Value) -> Vec<Finding> {
    serde_json::from_value(value.clone())
        .unwrap_or_else(|error| unreachable!("garimpo stored these findings: {error}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub screens: Vec<database::queries::designs::NewScreen>,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rendering {
    pub page: Option<Page>,
    pub variants: Vec<Rendered>,
    pub visited: Vec<crate::tours::Visited>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub system: System,
    pub screens: Vec<database::queries::designs::NewScreen>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Page(database::types::loops::ContextUrl),
    Tour(database::types::loops::Tour),
    Draft { html: database::types::design::DesignCode, css: database::types::design::DesignCode },
}

#[must_use]
pub fn is_at_each_size(screens: &[database::queries::designs::NewScreen]) -> bool {
    let all = database::types::design::DesignViewport::ALL;
    screens.len() == all.len()
        && all.iter().all(|size| screens.iter().any(|screen| screen.viewport == *size))
}

const FORBIDDEN_TAGS: [&str; 9] =
    ["script", "iframe", "frame", "object", "embed", "base", "meta", "link", "portal"];

fn is_handler(attribute: &str) -> bool {
    attribute
        .strip_prefix("on")
        .is_some_and(|event| event.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase()))
}

fn has_handler(html: &str) -> bool {
    html.split('=').rev().skip(1).any(|before| {
        let name = before
            .trim_end()
            .rsplit(|found: char| found.is_whitespace() || matches!(found, '"' | '\'' | '/'))
            .next();
        name.is_some_and(is_handler)
    })
}

#[must_use]
pub fn is_static(html: &str, css: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    if css.contains('<') || lower.contains("javascript:") || has_handler(&lower) {
        return false;
    }
    lower.split('<').skip(1).all(|tag| {
        let name: String = tag.chars().take_while(char::is_ascii_alphanumeric).collect();
        !FORBIDDEN_TAGS.contains(&name.as_str())
    })
}

#[must_use]
pub fn improves(goals: &[String]) -> Option<database::queries::designs::Improves> {
    let mut improves = database::queries::designs::Improves::default();
    for goal in goals {
        match goal.as_str() {
            "clarity" => improves.improves_clarity = true,
            "conversion" => improves.improves_conversion = true,
            "accessibility" => improves.improves_accessibility = true,
            "consistency" => improves.improves_consistency = true,
            _ => return None,
        }
    }
    improves.something().then_some(improves)
}

pub const GOALS: [&str; 4] = ["clarity", "conversion", "accessibility", "consistency"];

#[must_use]
pub fn goals(improves: database::queries::designs::Improves) -> Vec<&'static str> {
    let flags = [
        improves.improves_clarity,
        improves.improves_conversion,
        improves.improves_accessibility,
        improves.improves_consistency,
    ];
    GOALS.into_iter().zip(flags).filter(|(_, improved)| *improved).map(|(goal, _)| goal).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_design_is_markup_and_style_alone() {
        for (html, css) in [
            ("<main><h1>Hi</h1><button class=\"on\">Go</button></main>", "h1 { color: red }"),
            ("<p>Turn it on = off</p><p>a < b</p>", ""),
            ("<a href=\"/pricing?on=1\" data-on='x'>Buy</a>", ""),
        ] {
            assert!(super::is_static(html, css), "{html}");
        }
        for (html, css) in [
            ("<script>alert(1)</script>", ""),
            ("<p><SCRIPT src=x>", ""),
            ("<img src=x onerror=alert(1)>", ""),
            ("<img src=\"x\"onerror = alert(1)>", ""),
            ("<svg/onload=alert(1)>", ""),
            ("<img src=x alt=\">\" onerror=alert(1)>", ""),
            ("<img src=x alt=\"<\" title=\">\" onerror=alert(1)>", ""),
            ("<a href=\"JavaScript:alert(1)\">x</a>", ""),
            ("<iframe src=\"https://a.example\"></iframe>", ""),
            ("<meta http-equiv=refresh>", ""),
            ("<p>x</p>", "</style><script>"),
        ] {
            assert!(!super::is_static(html, css), "{html} {css}");
        }
    }

    #[test]
    fn a_variant_improves_something_that_garimpo_knows() {
        let goals = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        for goal in super::GOALS {
            let improves = super::improves(&goals(&[goal])).unwrap();
            assert_eq!(super::goals(improves), [goal]);
        }
        assert!(super::improves(&[]).is_none());
        assert!(super::improves(&goals(&["clarity", "beauty"])).is_none());
    }

    #[test]
    fn what_a_page_says_is_bounded_and_tidy() {
        let long = "x".repeat(super::TEXT_BYTES_MAX * 2);
        let system = super::System {
            colors: (0..40)
                .map(|index| super::Token { value: format!("#{index:03}\u{0}{long}"), uses: 2 })
                .collect(),
            fonts: ["a", "b"]
                .map(|end| super::Token { value: format!("{long}{end}"), uses: 1 })
                .to_vec(),
            inconsistencies: vec!["two grays\nare close".to_owned()],
            ..super::System::default()
        };
        let parsed = super::System::parse(&system.json().to_string()).unwrap();
        assert_eq!(parsed.colors.len(), super::LIST_MAX);
        assert_eq!(parsed.colors[0].value.len(), super::TEXT_BYTES_MAX);
        assert!(parsed.colors[0].value.starts_with("#000 x"));
        assert_eq!(parsed.fonts.len(), 1);
        assert_eq!(super::System::stored(&parsed.json()), parsed);
        assert!(parsed.text().contains("Inconsistencies:\n- two grays are close\n"));
        assert!(super::System::parse("{}").is_err());
    }

    #[test]
    fn findings_that_block_come_first_and_survive_the_limit() {
        let finding = |blocks| super::Finding {
            check: super::Check::Contrast,
            blocks,
            viewport: super::Viewport::Mobile,
            element: "p".to_owned(),
            detail: "2.1:1".to_owned(),
        };
        let mut all = vec![finding(false); super::FINDINGS_MAX];
        all.push(finding(true));
        let parsed = super::parse_findings(&serde_json::to_string(&all).unwrap()).unwrap();
        assert_eq!(parsed.len(), super::FINDINGS_MAX);
        assert!(parsed[0].blocks && !parsed[1].blocks);
    }
}
