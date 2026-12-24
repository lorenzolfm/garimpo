const QUOTES: [char; 2] = ['"', '`'];
const LINE_FILTERS: [&str; 6] = ["|=", "|~", "|>", "!=", "!~", "!>"];
const COMPARISONS: [&str; 9] = ["=~", "==", "!=", "!~", ">=", "<=", "=", ">", "<"];
const FLAGS: [&str; 2] = ["--strict", "--keep-empty"];
const REFUSED_STAGES: [&str; 6] =
    ["line_format", "label_format", "unwrap", "drop", "keep", "distinct"];

pub(super) fn matchers(
    cursor: &mut crate::scope::lex::Cursor<'_>,
    quotes: &[char],
) -> Result<Vec<crate::scope::Matcher>, crate::scope::Refused> {
    cursor.expect("{")?;
    let mut matchers = Vec::new();
    while !cursor.take("}") {
        let label = name(cursor)?;
        let op = if cursor.take("=~") {
            crate::scope::MatchOp::Regex
        } else if cursor.take("!~") {
            crate::scope::MatchOp::NotRegex
        } else if cursor.take("!=") {
            crate::scope::MatchOp::NotEqual
        } else if cursor.take("=") {
            crate::scope::MatchOp::Equal
        } else {
            return Err(cursor.unexpected("one of = != =~ !~"));
        };
        let value = cursor.string(quotes)?.ok_or_else(|| cursor.unexpected("a quoted string"))?;
        matchers.push(crate::scope::Matcher { label, op, value });
        if !cursor.take(",") {
            cursor.expect("}")?;
            break;
        }
    }
    Ok(matchers)
}

fn peek_name<'a>(cursor: &crate::scope::lex::Cursor<'a>) -> Option<&'a str> {
    cursor.peek_word(crate::scope::lex::starts_name, crate::scope::lex::continues_name)
}

fn name(cursor: &mut crate::scope::lex::Cursor<'_>) -> Result<String, crate::scope::Refused> {
    let found = peek_name(cursor).ok_or_else(|| cursor.unexpected("a label name"))?;
    Ok(cursor.take_word(found).to_owned())
}

pub(super) fn selector(text: &str) -> Result<Vec<crate::scope::Matcher>, crate::scope::Refused> {
    let mut cursor = crate::scope::lex::Cursor::new(text)?;
    let found = matchers(&mut cursor, &QUOTES)?;
    if !cursor.is_done() {
        return Err(cursor.unexpected("the end of the selector"));
    }
    Ok(found)
}

const UNITS: [(char, u64); 5] = [('s', 1), ('m', 60), ('h', 3_600), ('d', 86_400), ('w', 604_800)];

pub(super) fn lookback(query: &str) -> std::time::Duration {
    let ranges = query.split('[').skip(1).filter_map(|rest| {
        let range = rest.split(']').next()?.trim();
        let digits = range.bytes().take_while(u8::is_ascii_digit).count();
        let count: u64 = range[..digits].parse().ok()?;
        let unit = range[digits..].chars().next()?;
        let (_, seconds) = UNITS.into_iter().find(|(name, _)| *name == unit)?;
        Some(std::time::Duration::from_secs(count.saturating_mul(seconds)))
    });
    ranges.max().unwrap_or_default()
}

pub(super) fn reports(query: &str) -> Result<Option<String>, crate::scope::Refused> {
    let Some(at) = query.find('{') else {
        return Err(crate::scope::Refused::new("the query selects no stream"));
    };
    let mut cursor = crate::scope::lex::Cursor::new(&query[at..])?;
    let found = matchers(&mut cursor, &QUOTES)?;
    let kept = crate::scope::without_conditions(&found);
    let narrows = |matcher: &&crate::scope::Matcher| {
        matches!(matcher.op, crate::scope::MatchOp::Equal | crate::scope::MatchOp::Regex)
            && !matcher.value.is_empty()
    };
    if !kept.iter().any(narrows) {
        return Ok(None);
    }
    let window = lookback(query).as_secs().max(60);
    let selector = crate::scope::join(kept, ", ");
    Ok(Some(format!("sum(count_over_time({{{selector}}} [{window}s]))")))
}

struct Pipeline<'a> {
    cursor: crate::scope::lex::Cursor<'a>,
    printed: Vec<String>,
    depth: usize,
}

impl Pipeline<'_> {
    fn print(&mut self, text: impl Into<String>) {
        self.printed.push(text.into());
    }

    fn take(&mut self, symbol: &'static str) -> bool {
        let taken = self.cursor.take(symbol);
        if taken {
            self.print(symbol);
        }
        taken
    }

    fn take_name(&mut self, word: &str) -> bool {
        let found = peek_name(&self.cursor) == Some(word);
        if found {
            self.cursor.take_word(word);
            self.print(word);
        }
        found
    }

    fn string(&mut self) -> Result<(), crate::scope::Refused> {
        let value = self
            .cursor
            .string(&QUOTES)?
            .ok_or_else(|| self.cursor.unexpected("a quoted string"))?;
        self.print(crate::scope::lex::quote(&value));
        Ok(())
    }

    fn address(&mut self) -> Result<bool, crate::scope::Refused> {
        if !self.take_name("ip") {
            return Ok(false);
        }
        self.cursor.expect("(")?;
        self.print("(");
        self.string()?;
        self.cursor.expect(")")?;
        self.print(")");
        Ok(true)
    }

    fn line_filter(&mut self) -> Result<(), crate::scope::Refused> {
        loop {
            if !self.address()? {
                self.string()?;
            }
            if !self.take_name("or") {
                return Ok(());
            }
        }
    }

    fn stage(&mut self) -> Result<(), crate::scope::Refused> {
        let Some(word) = peek_name(&self.cursor) else {
            return self.label_filter();
        };
        if REFUSED_STAGES.contains(&word) {
            return Err(crate::scope::Refused::new(format!("the stage {word:?} isn't allowed")));
        }
        match word {
            "json" | "logfmt" => {
                self.take_name(word);
                self.extractions()
            },
            "pattern" | "regexp" => {
                self.take_name(word);
                self.string()
            },
            "unpack" | "decolorize" => {
                self.take_name(word);
                Ok(())
            },
            _ => self.label_filter(),
        }
    }

    fn extractions(&mut self) -> Result<(), crate::scope::Refused> {
        while let Some(flag) = self.cursor.take_symbol(&FLAGS) {
            self.print(flag);
        }
        while peek_name(&self.cursor).is_some() {
            let label = name(&mut self.cursor)?;
            self.print(label);
            if self.take("=") {
                self.string()?;
            }
            if !self.take(",") {
                break;
            }
        }
        Ok(())
    }

    fn label_filter(&mut self) -> Result<(), crate::scope::Refused> {
        self.depth += 1;
        if self.depth > crate::scope::DEPTH_MAX {
            return Err(crate::scope::Refused::new(format!(
                "the pipeline nests over {} deep",
                crate::scope::DEPTH_MAX
            )));
        }
        loop {
            if self.take("(") {
                self.label_filter()?;
                self.cursor.expect(")")?;
                self.print(")");
            } else {
                self.comparison()?;
            }
            if !(self.take_name("and") || self.take_name("or") || self.take(",")) {
                break;
            }
        }
        self.depth -= 1;
        Ok(())
    }

    fn comparison(&mut self) -> Result<(), crate::scope::Refused> {
        let label = name(&mut self.cursor)?;
        self.print(label);
        let comparison = self
            .cursor
            .take_symbol(&COMPARISONS)
            .ok_or_else(|| self.cursor.unexpected("a comparison"))?;
        self.print(comparison);
        if self.address()? {
            return Ok(());
        }
        let sign = if self.cursor.take("-") { "-" } else { "" };
        let amount = |next: char| next.is_ascii_alphanumeric() || next == '.';
        let number = self.cursor.peek_word(|first| first.is_ascii_digit(), amount);
        if let Some(number) = number {
            self.cursor.take_word(number);
            self.print(format!("{sign}{number}"));
            return Ok(());
        }
        if sign.is_empty() { self.string() } else { Err(self.cursor.unexpected("a number")) }
    }
}

pub(super) fn pipeline(text: &str) -> Result<String, crate::scope::Refused> {
    let cursor = crate::scope::lex::Cursor::new(text)?;
    let mut pipeline = Pipeline { cursor, printed: Vec::new(), depth: 0 };
    while !pipeline.cursor.is_done() {
        if let Some(filter) = pipeline.cursor.take_symbol(&LINE_FILTERS) {
            pipeline.print(filter);
            pipeline.line_filter()?;
        } else if pipeline.take("|") {
            pipeline.stage()?;
        } else {
            return Err(pipeline.cursor.unexpected(
                "a pipeline stage, as garimpo writes the stream selector: one of | |= != |~ !~",
            ));
        }
    }
    Ok(pipeline.printed.join(" "))
}
