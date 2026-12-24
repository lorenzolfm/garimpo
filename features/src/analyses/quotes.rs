pub const LEFT_OUT: &str = "[log line left out]";
pub const PHRASE_WORDS: usize = 5;
pub const LINE_WORDS_MIN: usize = 3;

const LETTERS_MIN: usize = 2;
const TELLING_WORDS_MIN: usize = 2;
const SPACES_MIN: usize = 2;
pub const LOG_FEEDS_MAX: u16 = 8;

const _: () = assert!(LINE_WORDS_MIN < PHRASE_WORDS);
const _: () = assert!(TELLING_WORDS_MIN <= LINE_WORDS_MIN);

struct Word {
    text: String,
    at: std::ops::Range<usize>,
    spaces_before: usize,
}

fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    let mut spaces = 0;
    let ends = text.char_indices().map(|(at, found)| (at, Some(found)));
    for (at, found) in ends.chain([(text.len(), None)]) {
        match (start, found.is_some_and(char::is_alphanumeric)) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let text = text[from..at].to_lowercase();
                words.push(Word { text, at: from..at, spaces_before: spaces });
                start = None;
            },
            (None, false) | (Some(_), true) => {},
        }
        spaces += usize::from(found.is_some_and(char::is_whitespace));
    }
    words
}

fn phrase(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

fn is_telling(words: &[Word]) -> bool {
    let tells = |word: &&Word| {
        word.text.chars().count() >= LETTERS_MIN && word.text.chars().all(char::is_alphabetic)
    };
    words.iter().filter(tells).count() >= TELLING_WORDS_MIN
}

fn is_one_name(words: &[Word]) -> bool {
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        unreachable!("a phrase has {LINE_WORDS_MIN} words or more");
    };
    last.spaces_before - first.spaces_before < SPACES_MIN
}

fn runs(
    words: &[Word],
    count: usize,
    known: &std::collections::BTreeSet<String>,
) -> Vec<std::ops::Range<usize>> {
    assert!((LINE_WORDS_MIN..=PHRASE_WORDS).contains(&count));
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (start, words) in words.windows(count).enumerate() {
        if !known.contains(&phrase(words)) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.end == start => run.end = start + 1,
            Some(_) | None => runs.push(start..start + 1),
        }
    }
    runs
}

#[derive(Debug, Default)]
pub struct Quotes {
    written: std::collections::BTreeSet<String>,
    quoted: std::collections::BTreeSet<String>,
}

impl Quotes {
    #[must_use]
    pub fn of<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut phrases = std::collections::BTreeSet::new();
        for text in texts {
            let words = words(text);
            for count in LINE_WORDS_MIN..=PHRASE_WORDS {
                phrases.extend(words.windows(count).map(phrase));
            }
        }
        Self { written: phrases, quoted: std::collections::BTreeSet::new() }
    }

    pub fn read(&mut self, lines: &str) {
        for line in lines.lines() {
            self.read_line(line);
            if line.contains('"') {
                line.split('"').for_each(|value| self.read_line(value));
            }
        }
    }

    fn read_line(&mut self, line: &str) {
        let words = words(line);
        if words.len() < LINE_WORDS_MIN {
            return;
        }
        let count = words.len().min(PHRASE_WORDS);
        for run in runs(&words, count, &self.written) {
            let copied = || words.windows(count).skip(run.start).take(run.len());
            if copied().any(is_telling) {
                self.quoted.extend(copied().map(phrase));
            }
        }
    }

    #[must_use]
    pub fn without(&self, text: &str) -> Option<String> {
        if self.quoted.is_empty() {
            return None;
        }
        let words = words(text);
        let mut cuts: Vec<std::ops::Range<usize>> = Vec::new();
        for count in LINE_WORDS_MIN..=PHRASE_WORDS {
            for run in runs(&words, count, &self.quoted) {
                let mut copied = words.windows(count).skip(run.start).take(run.len());
                if copied.any(|found| is_telling(found) && !is_one_name(found)) {
                    let (first, last) = (&words[run.start], &words[run.end + count - 2]);
                    cuts.push(first.at.start..last.at.end);
                }
            }
        }
        if cuts.is_empty() {
            return None;
        }
        cuts.sort_unstable_by_key(|cut| (cut.start, cut.end));
        let mut kept = String::with_capacity(text.len());
        let mut end = 0;
        for cut in cuts {
            if cut.start >= end {
                kept.push_str(&text[end..cut.start]);
                kept.push_str(LEFT_OUT);
            }
            end = end.max(cut.end);
        }
        kept.push_str(&text[end..]);
        Some(kept)
    }
}

struct Sources {
    logs: Vec<database::queries::signal_queries::Recorded>,
    texts: Vec<String>,
}

fn examples(finding: &database::queries::sentinel::SentinelFinding) -> Vec<String> {
    let templates = finding.evidence_json["templates"].as_array();
    templates
        .into_iter()
        .flatten()
        .flat_map(|template| [&template["example"], &template["template"]])
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

async fn sources(
    pool: &database::Pool,
    analysis: &database::queries::analyses::Analysis,
    token_id: database::types::McpTokenId,
) -> Result<Sources, database::Error> {
    let fingerprint = analysis.finding_fingerprint.clone();
    pool.read(async move |connection| {
        let logs = database::queries::signal_queries::logs_of_token(connection, token_id).await?;
        let mut texts = match &fingerprint {
            None => Vec::new(),
            Some(fingerprint) => {
                let found =
                    database::queries::sentinel::get_finding(connection, fingerprint).await?;
                found.as_ref().map_or_default(examples)
            },
        };
        for read in database::queries::job_log_reads::of_token(connection, token_id).await? {
            let bytes = |at: database::types::NonNegativeBigint| {
                u64::try_from(*at).unwrap_or_else(|_| unreachable!("a position isn't negative"))
            };
            let (start, end) = (bytes(read.start_byte), bytes(read.end_byte));
            let chunks = database::queries::mcp_read::read_job_log_chunks_for_range(
                connection,
                read.job_id,
                start,
                end,
            )
            .await?;
            let bytes = crate::mcp::slice_log_chunks(&chunks, start, end);
            texts.push(crate::github::strip_ansi(&String::from_utf8_lossy(&bytes)));
        }
        Ok(Sources { logs, texts })
    })
    .await
}

pub(super) async fn left_out(
    garimpo: crate::signals::Garimpo<'_>,
    analysis: &database::queries::analyses::Analysis,
    token_id: database::types::McpTokenId,
    found: &crate::analyses::answer::Investigated,
) -> Result<
    Result<crate::analyses::answer::Investigated, crate::analyses::verify::Unavailable>,
    database::Error,
> {
    let mut found = found.clone();
    let mut quotes = Quotes::of(found.prose_mut().into_iter().map(|text| text.as_str()));
    if quotes.written.is_empty() {
        return Ok(Ok(found));
    }
    let Sources { logs, texts } = sources(garimpo.pool, analysis, token_id).await?;
    let too_many = logs.len() >= usize::from(database::queries::signal_queries::LOGS_REREAD_MAX);
    for text in &texts {
        quotes.read(text);
    }
    let mut by_feed: std::collections::BTreeMap<
        database::types::Uuidv7,
        Vec<database::queries::signal_queries::Recorded>,
    > = std::collections::BTreeMap::new();
    let mut asked = std::collections::BTreeSet::new();
    for log in logs {
        let (start, end) = (log.window_start, log.window_end);
        if asked.insert((log.feed, log.query.as_str().to_owned(), start, end)) {
            by_feed.entry(log.feed).or_default().push(log);
        }
    }
    if too_many || by_feed.len() > usize::from(LOG_FEEDS_MAX) {
        tracing::warn!(analysis = %*analysis.public_id, "read too many logs to compare with");
        return Ok(Err(crate::analyses::verify::Unavailable));
    }
    let project_id = analysis.project_id;
    for (feed, results) in by_feed {
        let mut read = |line: &str| quotes.read(line);
        let reading =
            crate::signals::read_logs_again(garimpo, project_id, feed, &results, &mut read);
        if let crate::signals::Outcome::Refused(refusal) = reading.await? {
            tracing::info!(%refusal, "the logs that an analysis read can't be read again");
            return Ok(Err(crate::analyses::verify::Unavailable));
        }
    }
    for text in found.prose_mut() {
        if let Some(without) = quotes.without(text) {
            *text = without;
        }
    }
    Ok(Ok(found))
}

#[cfg(test)]
mod tests {
    fn without(text: &str, logs: &[&str]) -> Option<String> {
        let mut quotes = super::Quotes::of([text]);
        for line in logs {
            quotes.read(line);
        }
        quotes.without(text)
    }

    #[test]
    fn a_line_that_an_agent_copied_is_left_out() {
        let line = "2026-12-24T05:00:00Z ERROR payment 8812 of alice@example.com was declined";
        let text = "Payments fail. The log says `ERROR payment 8812 of alice@example.com was \
                    declined`, each minute.";
        assert_eq!(
            without(text, &["another line of the same log", line]).unwrap(),
            "Payments fail. The log says `[log line left out]`, each minute."
        );
        assert_eq!(without(text, &["another line of the same log"]), None);
    }

    #[test]
    fn a_message_inside_a_structured_line_is_a_line() {
        let text = "It logs user alice locked out and stops.";
        let expected = "It logs [log line left out] and stops.";
        for line in [
            r#"{"level":"info","msg":"user alice locked out"}"#,
            r#"level=info msg="user alice locked out" ts=1"#,
            "User alice: locked out!",
            "at first\nuser alice locked out\nat last",
        ] {
            assert_eq!(without(text, &[line]).as_deref(), Some(expected), "{line}");
        }
    }

    #[test]
    fn what_only_resembles_a_line_stays() {
        for (text, line) in [
            ("The pod was killed and it restarted.", "the pod was killed by the kernel"),
            ("Since 2026-12-24 05:00:00 it fails.", "2026-12-24 05:00:00 it works"),
            ("Two errors.", "two errors"),
            ("`cart::tests::it_expires_after_two_seconds` fails.", "it expires after two seconds"),
            (
                "28 are in `src/pricing/coupon_rules.rs`.",
                "28 missed in src/pricing/coupon_rules.rs",
            ),
        ] {
            assert_eq!(without(text, &[line]), None, "{text}");
        }
    }

    #[test]
    fn the_numbers_of_a_copied_line_go_with_its_words() {
        let line = "sshd: login failed for user 8812 from 10.1.2.3 port 55321";
        let copied = "It says `login failed for user 8812 from 10.1.2.3 port 55321` often.";
        assert_eq!(without(copied, &[line]).unwrap(), "It says `[log line left out]` often.");
        let apart = "Logins fail. Traffic from 10.1.2.3 port 55321 is the most.";
        assert_eq!(without(apart, &[line]), None);
        let both = format!("{copied} {apart}");
        let expected = format!("It says `[log line left out]` often. {apart}");
        assert_eq!(without(&both, &[line]).unwrap(), expected);
    }

    #[test]
    fn quotes_that_touch_are_left_out_once() {
        let text = "é one two three four five six seven é";
        let line = "one two three four five six seven";
        assert_eq!(without(text, &[line]).unwrap(), "é [log line left out] é");
        let separate = "one two three four five, then six of them, and three four five six seven";
        assert_eq!(
            without(separate, &[line]).unwrap(),
            "[log line left out], then six of them, and [log line left out]"
        );
    }
}
