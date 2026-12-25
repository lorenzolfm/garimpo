#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Product,
    Growth,
    Engineering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pages {
    Unused,
    Optional,
    Needed,
    NeededWithCompetitors,
    Redesigned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    Anything,
    Signal,
    Run,
    OwnPage,
    PageItem,
    AccessibilityItem,
    MeasureOrSignal,
    BothSides,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misfit {
    Redesign,
    Pages,
    Reads,
}

impl std::fmt::Display for Misfit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Redesign => "only the better-page template redesigns a page, and needs it",
            Self::Pages => "the pages don't fit this template",
            Self::Reads => "the loop must read what this template has to cite",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Template {
    pub slug: &'static str,
    pub name: &'static str,
    pub area: Area,
    pub purpose: &'static str,
    pub objective: &'static str,
    pub cadence: database::types::loops::LoopCadence,
    pub reads: &'static [database::types::loops::LoopRead],
    pub runs_per_week_max: i16,
    pub tokens_per_week_max: i64,
    pub pages: Pages,
    pub proof: Proof,
    pub evidence: &'static str,
    pub framing: &'static str,
}

const RUNS: database::types::loops::LoopRead = database::types::loops::LoopRead::Runs;
const JOB_LOGS: database::types::loops::LoopRead = database::types::loops::LoopRead::JobLogs;
const TESTS: database::types::loops::LoopRead = database::types::loops::LoopRead::Tests;
const SIGNALS: database::types::loops::LoopRead = database::types::loops::LoopRead::Signals;
const INSIGHTS: database::types::loops::LoopRead = database::types::loops::LoopRead::Insights;

const WEEKLY: database::types::loops::LoopCadence = database::types::loops::LoopCadence::Weekly;
const MANUAL: database::types::loops::LoopCadence = database::types::loops::LoopCadence::Manual;

const TOKENS: i64 = 5_000_000;

pub const ALL: [Template; 14] = [
    Template {
        slug: "ux-review",
        name: "UX review",
        area: Area::Product,
        purpose: "Walk the key journeys, find friction and propose fixes.",
        objective: "\
Make the key journeys of this product easier. Go through the pages in the order a person meets \
them, and find where someone would hesitate, get lost or give up: an unclear next step, too much \
to read, a hidden or crowded action, a dead end, a state that explains nothing, a layout that \
breaks on a phone. Prefer the few problems that hurt the most people.",
        cadence: WEEKLY,
        reads: &[INSIGHTS],
        runs_per_week_max: 2,
        tokens_per_week_max: TOKENS,
        pages: Pages::Needed,
        proof: Proof::OwnPage,
        evidence: "\
Cite the screenshot of each page where the friction shows, at the size where it is worst, and say \
in note what a person sees and what they were trying to do. Cite the element too when one element \
is the problem.",
        framing: "\
Frame the options as different ways through the journey: a small change to the page as it is, a \
restructured page, or a step that goes away. When the fix changes a layout, say in the brief which \
page to redraw, so that its variants can be compared on the design canvas.",
    },
    Template {
        slug: "accessibility",
        name: "Accessibility",
        area: Area::Product,
        purpose: "Find WCAG 2.2 AA problems, down to the exact element.",
        objective: "\
Let everyone use this product, with a keyboard, a screen reader, large text or low vision. Look \
for failures of WCAG 2.2 AA on the listed pages. Start from what the automated checks found, then \
judge what they can't: meaning that only color carries, labels that don't say what happens, text \
that is too small, a reading order that makes no sense, errors that don't say how to recover.",
        cadence: WEEKLY,
        reads: &[],
        runs_per_week_max: 2,
        tokens_per_week_max: TOKENS,
        pages: Pages::Needed,
        proof: Proof::AccessibilityItem,
        evidence: "\
Cite the exact element of each problem by the id of its finding, or of its line in the page's \
elements for a problem that only you noticed. Name the WCAG success criterion in problem, with its \
number and level. Group the same failure on many elements into one suggestion.",
        framing: "\
Frame the options as a fix of these elements, and a fix of the shared component, color or style \
that they come from. Say in risk what would look different.",
    },
    Template {
        slug: "web-performance",
        name: "Web performance",
        area: Area::Product,
        purpose: "Keep pages fast: Core Web Vitals, bundle size and slow endpoints.",
        objective: "\
Make the pages of this product load and respond faster. Compare the pages with the limits of the \
Core Web Vitals (LCP 2500 ms, CLS 0.1) and with each other. Look for scripts, images and fonts \
that are too heavy, requests that block or repeat, and slow endpoints. When this loop may read \
signals, look for the endpoints with the worst latency there.",
        cadence: WEEKLY,
        reads: &[SIGNALS, INSIGHTS],
        runs_per_week_max: 2,
        tokens_per_week_max: TOKENS,
        pages: Pages::Needed,
        proof: Proof::MeasureOrSignal,
        evidence: "\
Cite the measured value of the page and size that you want to improve, or the latency signal of \
the slow endpoint. Give the value and its target in problem. The page numbers come from one visit \
without throttling on garimpo's runner, so phones and slow networks are worse. Don't report a \
difference that one visit can't show.",
        framing: "\
Frame the options by what they save and what they cost: load less, load later, or make the server \
faster. Say in impact which measure moves and by roughly how much.",
    },
    Template {
        slug: "competitor-parity",
        name: "Competitor parity",
        area: Area::Growth,
        purpose: "Compare key journeys and features with named competitors.",
        objective: "\
Know where this product is behind its named competitors, and where it is ahead. Compare the same \
journey or feature on both sides, as a new customer would. Suggest closing a gap only when it \
would matter to this product's own audience. Being different is fine.",
        cadence: WEEKLY,
        reads: &[],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::NeededWithCompetitors,
        proof: Proof::BothSides,
        evidence: "\
Cite a page of this product and the matching page of a competitor. Fill comparison with the gap \
table: one row for each aspect, with what this product does and what each competitor does, by \
name. Only write what the screenshots and texts show. If a page doesn't show something, write \
\"not shown\" instead of \"no\".",
        framing: "\
Frame the options as matching the competitor, solving the same need in this product's own way, and \
leaving the gap while saying why. Never propose copying a competitor's text, art or name.",
    },
    Template {
        slug: "marketing-growth",
        name: "Marketing and growth",
        area: Area::Growth,
        purpose: "Clearer landing pages, better search and social previews, more activation.",
        objective: "\
Help more of the right people find this product, understand it and start using it. Look at whether \
the landing page says what it is, for whom and what to do next. Check search titles, descriptions, \
structured data and the sitemap, and the cards that social networks show. Look at the first steps \
of a new person and, when there are signals for it, where they drop out. Pricing ideas are welcome \
when the project sells something.",
        cadence: WEEKLY,
        reads: &[SIGNALS, INSIGHTS],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::Needed,
        proof: Proof::Anything,
        evidence: "\
Cite the page and the finding or element that shows the problem: the title, the missing \
description, the headline. For a funnel, cite the signals of the step before and the step after. \
Say that something is a guess when no number supports it.",
        framing: "\
Frame the options as different bets on who comes and why. Put the exact proposed texts in the \
brief: headline, title, description. Say in impact how to tell afterwards whether it worked.",
    },
    Template {
        slug: "product-analytics",
        name: "Product analytics",
        area: Area::Growth,
        purpose: "Watch retention, drop-off and odd changes in how people use it.",
        objective: "\
Understand how people use this product and what changed. Look at activity over time, at how many \
people come back, at where they drop out between one step and the next, and at sudden changes that \
nobody announced. Start from the queries in the project's notes, if there are any. Work with \
totals: never look at or name one person.",
        cadence: WEEKLY,
        reads: &[SIGNALS, INSIGHTS],
        runs_per_week_max: 2,
        tokens_per_week_max: TOKENS,
        pages: Pages::Optional,
        proof: Proof::Signal,
        evidence: "\
Cite a metric over a window that is long enough to show the change. garimpo draws a chart of each \
metric that you cite, so cite the series where the change is visible, and the one to compare it \
with. Check that a drop isn't a gap in the data or a release before you call it a change in \
behavior.",
        framing: "\
Frame the options as a change to the product, an experiment that would tell you more, and a \
measurement that is missing today. Say which number should move and by when.",
    },
    Template {
        slug: "content-copy",
        name: "Content and copy",
        area: Area::Growth,
        purpose: "One clear voice, consistent terms and natural translations.",
        objective: "\
Make every text of this product clear, consistent and natural in its own language. Look for \
unclear or stiff sentences, one thing with two names, a tone that changes from page to page, \
typos, and translations that sound translated or are missing. Follow the languages and the tone in \
the project's notes. When the product is in Brazilian Portuguese, judge it as a Brazilian reader \
would.",
        cadence: WEEKLY,
        reads: &[],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::Needed,
        proof: Proof::PageItem,
        evidence: "\
Cite the element that holds each text and quote the text word by word in note, in its own \
language. Group texts with the same problem into one suggestion.",
        framing: "\
Frame the options as different voices or terms, not as different typos. Put a table of the current \
and the new texts in the brief, in the product's language.",
    },
    Template {
        slug: "better-page",
        name: "Better page",
        area: Area::Product,
        purpose: "Redraw one page, with variants to compare on a canvas.",
        objective: "\
Make this page clearer and easier to use, for the people who use it most. Keep what works and \
what makes it part of the product.",
        cadence: MANUAL,
        reads: &[],
        runs_per_week_max: 20,
        tokens_per_week_max: 10_000_000,
        pages: Pages::Redesigned,
        proof: Proof::Anything,
        evidence: "\
The screenshots of the page are the evidence. Say what in them is the problem.",
        framing: "\
Make the variants differ in how they solve the problem, not only in how they look.",
    },
    Template {
        slug: "trustworthy-tests",
        name: "Trustworthy tests",
        area: Area::Engineering,
        purpose: "Find flaky, slow or misleading tests.",
        objective: "\
Keep the test suite trustworthy. A red run should mean a real problem, and a green one should mean \
that the code works. Look for tests that fail and pass on the same commit, failures that people \
answer by running again, and mutation or fuzz results that show code that no test checks.",
        cadence: WEEKLY,
        reads: &[RUNS, JOB_LOGS, TESTS],
        runs_per_week_max: 3,
        tokens_per_week_max: TOKENS,
        pages: Pages::Unused,
        proof: Proof::Run,
        evidence: "\
Cite the runs where the test failed, and one where it passed with the same code if there is one. \
Name the test exactly as the log does.",
        framing: "\
Frame the options as fixing the cause, making the test narrower, and removing it. Running it again \
until it passes is not an option.",
    },
    Template {
        slug: "reliability",
        name: "Reliability",
        area: Area::Engineering,
        purpose: "Find what breaks or is about to, before people notice.",
        objective: "\
Keep this service up and correct. Look for errors that repeat, restarts, latency or queues that \
grow, limits that come closer, and failures that something hides by trying again. Prefer the cause \
that explains several symptoms.",
        cadence: WEEKLY,
        reads: &[RUNS, SIGNALS, INSIGHTS],
        runs_per_week_max: 3,
        tokens_per_week_max: TOKENS,
        pages: Pages::Unused,
        proof: Proof::Signal,
        evidence: "\
Cite the signal that shows the failure and how often it happens, over a window that shows since \
when. Cite the run that shipped the change if the times match.",
        framing: "\
Frame the options as removing the cause, limiting the damage, and noticing it sooner. Say in risk \
what happens if nobody does anything.",
    },
    Template {
        slug: "security",
        name: "Security",
        area: Area::Engineering,
        purpose: "Find advisories, weak settings and suspicious traffic.",
        objective: "\
Make this project harder to abuse. Look for dependency advisories in the logs of CI, failed or \
skipped security checks, secrets or personal data in logs, bursts of refused logins or odd \
requests, and missing security headers on the listed pages. Rank by what an attacker could really \
do here.",
        cadence: WEEKLY,
        reads: &[RUNS, JOB_LOGS, SIGNALS, INSIGHTS],
        runs_per_week_max: 2,
        tokens_per_week_max: TOKENS,
        pages: Pages::Optional,
        proof: Proof::Anything,
        evidence: "\
Cite the run, signal or page finding that shows it. Name the advisory by its id. Never write a \
secret or a person's data in a suggestion: say where it is. Don't describe how to exploit the \
problem, because the issue may be public.",
        framing: "\
Frame the options as removing the weakness, making it harder to reach, and accepting it with a \
reason and a date to look again.",
    },
    Template {
        slug: "code-health",
        name: "Code health",
        area: Area::Engineering,
        purpose: "Find the parts of the code that cost the most to change.",
        objective: "\
Keep this code cheap to change. Use what CI knows: code whose mutants survive, crashes that \
fuzzing keeps finding in one place, parts that break again and again, warnings that everyone \
ignores, and dependencies that hold back updates.",
        cadence: WEEKLY,
        reads: &[RUNS, JOB_LOGS, TESTS],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::Unused,
        proof: Proof::Run,
        evidence: "\
Cite the runs that show the cost: the failures, the surviving mutants or the crash. You can't see \
the code, so name files and functions only as the runs name them.",
        framing: "\
Frame the options from a small, safe step to a deeper change. Say what each makes cheaper later.",
    },
    Template {
        slug: "ci-speed",
        name: "CI speed",
        area: Area::Engineering,
        purpose: "Shorten the wait between a push and its result.",
        objective: "\
Get the result of a push sooner without checking less. Compare recent runs, find the jobs that \
decide how long a run takes, and look for work that repeats, a cache that misses, a wait for a \
worker, and jobs that could run at the same time.",
        cadence: WEEKLY,
        reads: &[RUNS, JOB_LOGS],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::Unused,
        proof: Proof::Run,
        evidence: "\
Cite a typical slow run and, if there is one, a fast run to compare it with. Give the durations of \
the jobs that decide the total.",
        framing: "\
Frame the options as doing less, doing it once and doing it at the same time. Say in impact how \
many minutes a push saves. Never propose dropping a check only because it is slow.",
    },
    Template {
        slug: "alert-quality",
        name: "Alert quality",
        area: Area::Engineering,
        purpose: "Fewer false alarms, and an alarm for each real failure.",
        objective: "\
Make each alert worth waking up for. Look for probes and alerts that fire often and lead to \
nothing, several that fire for one cause, limits that no longer fit the traffic, and failures in \
the signals that no probe noticed.",
        cadence: WEEKLY,
        reads: &[SIGNALS, INSIGHTS],
        runs_per_week_max: 1,
        tokens_per_week_max: TOKENS,
        pages: Pages::Unused,
        proof: Proof::Signal,
        evidence: "\
Cite the signal behind the alert over the days when it fired, or the failure that no alert \
noticed. Say how often it fired and how often someone had to act.",
        framing: "\
Frame the options as a new limit, a different signal and no alert at all. Put the exact query and \
limit in the brief.",
    },
];

#[must_use]
pub fn find(slug: &str) -> Option<&'static Template> {
    static TEMPLATES: [Template; ALL.len()] = ALL;
    TEMPLATES.iter().find(|template| template.slug == slug)
}

#[must_use]
pub fn of(found: &database::queries::loops::Loop) -> Option<&'static Template> {
    found.template.as_ref().and_then(|slug| find(slug.as_str()))
}

impl Template {
    pub fn check(&self, settings: &database::queries::loops::LoopSettings) -> Result<(), Misfit> {
        if settings.page_url.is_some() != (self.pages == Pages::Redesigned) {
            return Err(Misfit::Redesign);
        }
        let tour = &settings.tour;
        let has_pages = match self.pages {
            Pages::Unused | Pages::Redesigned => tour.is_empty(),
            Pages::Optional => true,
            Pages::Needed => !tour.is_empty(),
            Pages::NeededWithCompetitors => tour.pages().iter().any(|page| page.is_competitor),
        };
        if !has_pages {
            return Err(Misfit::Pages);
        }
        let reads = settings.reads;
        let has_reads = match self.proof {
            Proof::Signal => reads.reads_signals,
            Proof::Run => reads.reads_runs || reads.reads_tests,
            Proof::Anything
            | Proof::OwnPage
            | Proof::PageItem
            | Proof::AccessibilityItem
            | Proof::MeasureOrSignal
            | Proof::BothSides => true,
        };
        if has_reads { Ok(()) } else { Err(Misfit::Reads) }
    }

    #[must_use]
    pub fn settings(
        &self,
        name: Option<database::types::loops::LoopName>,
        page_url: Option<database::types::loops::ContextUrl>,
        tour: database::types::loops::Tour,
    ) -> database::queries::loops::LoopSettings {
        let reads = self
            .reads
            .iter()
            .fold(database::queries::loops::LoopReads::default(), |reads, read| reads.with(*read));
        let constant = "a constant of this file, which its test checks";
        database::queries::loops::LoopSettings {
            name: name.unwrap_or_else(|| {
                self.name.try_into().unwrap_or_else(|_| unreachable!("{constant}"))
            }),
            objective: self.objective.try_into().unwrap_or_else(|_| unreachable!("{constant}")),
            cadence: self.cadence,
            reads,
            runs_per_week_max: self
                .runs_per_week_max
                .try_into()
                .unwrap_or_else(|_| unreachable!("{constant}")),
            tokens_per_week_max: self
                .tokens_per_week_max
                .try_into()
                .unwrap_or_else(|_| unreachable!("{constant}")),
            page_url,
            template: Some(self.slug.try_into().unwrap_or_else(|_| unreachable!("{constant}"))),
            tour,
        }
    }
}

impl Proof {
    #[must_use]
    pub fn is_given(self, new: &database::queries::suggestions::NewSuggestion) -> bool {
        let own = || new.pages.iter().filter(|cited| !cited.at.is_competitor);
        let is_item = |area: Option<crate::tours::Area>| {
            own().any(|cited| {
                let item = cited.finding_json.as_ref().map(crate::tours::Item::stored);
                item.is_some_and(|item| {
                    area.is_none_or(|area| {
                        item.area == area || item.area == crate::tours::Area::Element
                    })
                })
            })
        };
        match self {
            Self::Anything => true,
            Self::Signal => !new.signals.is_empty(),
            Self::Run => !new.runs.is_empty(),
            Self::OwnPage => own().next().is_some(),
            Self::PageItem => is_item(None),
            Self::AccessibilityItem => is_item(Some(crate::tours::Area::Accessibility)),
            Self::MeasureOrSignal => {
                !new.signals.is_empty() || own().any(|cited| cited.measured.is_some())
            },
            Self::BothSides => {
                own().next().is_some()
                    && new.pages.iter().any(|cited| cited.at.is_competitor)
                    && new.comparison_json.as_array().is_some_and(|rows| !rows.is_empty())
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_loop_that_cannot_give_the_proof_of_its_template_is_refused() {
        let page = |is_competitor| database::types::loops::TourPage {
            url: format!("https://{is_competitor}.example").try_into().unwrap(),
            label: "Home".try_into().unwrap(),
            is_competitor,
        };
        let check = |slug: &str, redesign: bool, pages: Vec<database::types::loops::TourPage>| {
            let template = super::find(slug).unwrap();
            let url = redesign.then(|| page(false).url);
            template.check(&template.settings(None, url, pages.try_into().unwrap()))
        };
        assert_eq!(check("better-page", true, Vec::new()), Ok(()));
        assert_eq!(check("better-page", false, Vec::new()), Err(super::Misfit::Redesign));
        assert_eq!(check("ci-speed", true, Vec::new()), Err(super::Misfit::Redesign));
        assert_eq!(check("ci-speed", false, vec![page(false)]), Err(super::Misfit::Pages));
        assert_eq!(check("ux-review", false, Vec::new()), Err(super::Misfit::Pages));
        assert_eq!(check("competitor-parity", false, vec![page(false)]), Err(super::Misfit::Pages));
        for (slug, read) in [("reliability", super::RUNS), ("ci-speed", super::SIGNALS)] {
            let template = super::find(slug).unwrap();
            let mut settings =
                template.settings(None, None, database::types::loops::Tour::default());
            settings.reads = database::queries::loops::LoopReads::default().with(read);
            assert_eq!(template.check(&settings), Err(super::Misfit::Reads), "{slug}");
        }
    }

    #[test]
    fn each_template_makes_a_loop_that_can_give_its_proof() {
        let slugs: std::collections::BTreeSet<&str> =
            super::ALL.iter().map(|template| template.slug).collect();
        assert_eq!(slugs.len(), super::ALL.len());
        for template in &super::ALL {
            let tour = |is_competitor| database::types::loops::TourPage {
                url: format!("https://{is_competitor}.example").try_into().unwrap(),
                label: "Home".try_into().unwrap(),
                is_competitor,
            };
            let (page, pages) = match template.pages {
                super::Pages::Unused | super::Pages::Optional => (None, Vec::new()),
                super::Pages::Needed => (None, vec![tour(false)]),
                super::Pages::NeededWithCompetitors => (None, vec![tour(false), tour(true)]),
                super::Pages::Redesigned => (Some(tour(false).url), Vec::new()),
            };
            let settings = template.settings(None, page, pages.try_into().unwrap());
            assert!(settings.has_evidence(), "{}", template.slug);
            assert_eq!(template.check(&settings), Ok(()), "{}", template.slug);
            assert_eq!(settings.template.unwrap().as_str(), template.slug);
            match template.proof {
                super::Proof::OwnPage
                | super::Proof::PageItem
                | super::Proof::AccessibilityItem
                | super::Proof::MeasureOrSignal => {
                    assert_eq!(template.pages, super::Pages::Needed, "{}", template.slug);
                },
                super::Proof::BothSides => {
                    assert_eq!(template.pages, super::Pages::NeededWithCompetitors);
                },
                super::Proof::Anything | super::Proof::Signal | super::Proof::Run => {},
            }
        }
    }
}
