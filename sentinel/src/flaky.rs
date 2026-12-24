pub const WINDOW: time::Duration = time::Duration::days(14);
pub const FIX_GRACE: time::Duration = time::Duration::DAY;
pub const TESTS_PER_FAILURE_MAX: usize = 5;
pub const RUNS_SHOWN_MAX: usize = 10;
pub const FLAKES_MAX: usize = 50;

const BRANCHES_MIN: usize = 3;
const PASSES_BETWEEN_MIN: usize = 3;
const CHECK_COMMITS_MIN: usize = 2;

const _: () = assert!(WINDOW.is_positive());
const _: () = assert!(TESTS_PER_FAILURE_MAX > 0);
const _: () = assert!(RUNS_SHOWN_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed { tests: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub check: String,
    pub commit: String,
    pub setting: String,
    pub branch: String,
    pub run: String,
    pub at: time::OffsetDateTime,
    pub outcome: Outcome,
}

impl Attempt {
    fn same_code(&self, other: &Self) -> bool {
        self.check == other.check && self.commit == other.commit && self.setting == other.setting
    }

    fn passed(&self) -> bool {
        self.outcome == Outcome::Passed
    }

    fn failed(&self, name: &Name) -> bool {
        let Outcome::Failed { tests } = &self.outcome else { return false };
        let named = (1..=TESTS_PER_FAILURE_MAX).contains(&tests.len());
        match name {
            Name::Test(test) => named && tests.contains(test),
            Name::Check(check) => !named && self.check == *check,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Name {
    Test(String),
    Check(String),
}

impl Name {
    #[must_use]
    pub fn identity(&self) -> (String, String) {
        match self {
            Self::Test(test) => ("test".to_owned(), test.clone()),
            Self::Check(check) => ("check".to_owned(), check.clone()),
        }
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Test(test) => write!(formatter, "test {test}"),
            Self::Check(check) => write!(formatter, "check {check}"),
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    UnrelatedChanges,
    SameCommit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flake {
    pub name: Name,
    pub check: String,
    pub proof: Proof,
    pub failures: u32,
    pub attempts: u32,
    pub commits: u32,
    pub runs: Vec<String>,
}

#[must_use]
pub fn detect(
    attempts: &[Attempt],
    fixed_at: impl Fn(&Name) -> Option<time::OffsetDateTime>,
) -> Vec<Flake> {
    let mut names = std::collections::BTreeSet::new();
    for attempt in attempts {
        let Outcome::Failed { tests } = &attempt.outcome else { continue };
        if (1..=TESTS_PER_FAILURE_MAX).contains(&tests.len()) {
            names.extend(tests.iter().cloned().map(Name::Test));
        } else {
            names.insert(Name::Check(attempt.check.clone()));
        }
    }
    let mut ordered: Vec<&Attempt> = attempts.iter().collect();
    ordered.sort_by_key(|attempt| attempt.at);
    let mut flakes: Vec<Flake> = names
        .into_iter()
        .filter_map(|name| {
            let since = fixed_at(&name).map(|at| at + FIX_GRACE);
            examine(name, &ordered, since)
        })
        .collect();
    flakes.sort_by(|left, right| {
        (right.failures, right.proof)
            .cmp(&(left.failures, left.proof))
            .then_with(|| left.name.cmp(&right.name))
    });
    flakes.truncate(FLAKES_MAX);
    flakes
}

fn examine(name: Name, ordered: &[&Attempt], since: Option<time::OffsetDateTime>) -> Option<Flake> {
    let recent = ordered.iter().copied().filter(|item| since.is_none_or(|since| item.at > since));
    let failures: Vec<&Attempt> = recent.clone().filter(|item| item.failed(&name)).collect();
    let checks: std::collections::BTreeSet<&str> =
        failures.iter().map(|item| item.check.as_str()).collect();
    let passes: Vec<&Attempt> =
        recent.filter(|item| item.passed() && checks.contains(item.check.as_str())).collect();
    let (first, last) = (failures.first()?, failures.last()?);

    let healed = |failure: &Attempt| {
        passes.iter().any(|pass| pass.at > failure.at && pass.same_code(failure))
    };
    let healed_commits: std::collections::BTreeSet<&str> =
        failures.iter().filter(|item| healed(item)).map(|item| item.commit.as_str()).collect();
    let branches: std::collections::BTreeSet<&str> =
        failures.iter().map(|item| item.branch.as_str()).collect();
    let between = passes.iter().filter(|pass| pass.at > first.at && pass.at < last.at).count();
    let proof = match &name {
        Name::Test(_) if !healed_commits.is_empty() => Proof::SameCommit,
        Name::Check(_) if healed_commits.len() >= CHECK_COMMITS_MIN => Proof::SameCommit,
        Name::Test(_)
            if branches.len() >= BRANCHES_MIN
                && between >= PASSES_BETWEEN_MIN
                && passes.len() >= failures.len() =>
        {
            Proof::UnrelatedChanges
        },
        Name::Test(_) | Name::Check(_) => return None,
    };
    let commits: std::collections::BTreeSet<&str> =
        failures.iter().map(|item| item.commit.as_str()).collect();
    let runs = failures
        .iter()
        .rev()
        .take(RUNS_SHOWN_MAX)
        .map(|item| {
            if healed(item) {
                format!("{}: failed, then passed at the same commit", item.run)
            } else {
                format!("{}: failed", item.run)
            }
        })
        .collect();
    let flake = Flake {
        proof,
        check: last.check.clone(),
        failures: count(failures.len()),
        attempts: count(failures.len() + passes.len()),
        commits: count(commits.len()),
        runs,
        name,
    };
    assert!(flake.failures > 0 && flake.failures <= flake.attempts);
    assert!(flake.commits <= flake.failures);
    Some(flake)
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
