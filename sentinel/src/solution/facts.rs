const OWN_LABELS: [&str; 14] = [
    "Alert",
    "Alert text",
    "Crash",
    "Digest",
    "Error lines",
    "Machine",
    "Measured",
    "Metric",
    "Mutation run",
    "Reproducer",
    "Restarts",
    "Runs",
    "Shared service",
    "Traces",
];

const ABOUT_THE_RULE: [&str; 10] = [
    "alert is firing",
    "alert fired",
    "detected",
    "metric",
    "probe",
    "sentinel",
    "the alert",
    "the finding",
    "this finding",
    "threshold",
];

#[must_use]
pub fn is_own(source: &crate::solution::Source) -> bool {
    let is_given = source.id.strip_prefix('e').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    });
    is_given && OWN_LABELS.contains(&source.label.as_str())
}

fn repeats_the_rule(text: &str) -> bool {
    let text = text.to_lowercase();
    ABOUT_THE_RULE.iter().any(|about| crate::problem::mentions(&text, about))
}

#[must_use]
pub fn is_new(claim: &crate::solution::Claim, sources: &[crate::solution::Source]) -> bool {
    let cites_more = claim
        .sources
        .iter()
        .filter_map(|id| sources.iter().find(|source| source.id == *id))
        .any(|source| !is_own(source));
    cites_more && !repeats_the_rule(&claim.text)
}

#[must_use]
pub fn new_ones(
    finding: &crate::finding::Finding,
    claims: &[crate::solution::Claim],
    sources: &[crate::solution::Source],
) -> Vec<crate::solution::Claim> {
    let has_rules = crate::problem::of(finding).kind != crate::problem::Kind::Other;
    claims.iter().filter(|claim| !has_rules || is_new(claim, sources)).cloned().collect()
}
