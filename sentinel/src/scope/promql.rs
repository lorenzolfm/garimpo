const NODES_MAX: usize = 512;
const SELECTORS_MAX: usize = 16;
const SUBQUERIES_NESTED_MAX: usize = 2;
const SUBQUERY_POINTS_MAX: u64 = 11_000;
const SUBQUERY_STEP_DEFAULT_MS: u64 = 60_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1_000;
const LOOKBACK_MAX_DAYS: u64 = 14;

const QUOTES: [char; 3] = ['"', '\'', '`'];

const KEYWORDS: [&str; 12] = [
    "and",
    "atan2",
    "bool",
    "by",
    "group_left",
    "group_right",
    "ignoring",
    "offset",
    "on",
    "or",
    "unless",
    "without",
];

const AGGREGATIONS: [&str; 12] = [
    "avg",
    "bottomk",
    "count",
    "count_values",
    "group",
    "max",
    "min",
    "quantile",
    "stddev",
    "stdvar",
    "sum",
    "topk",
];

const FUNCTIONS: [&str; 59] = [
    "abs",
    "absent",
    "absent_over_time",
    "avg_over_time",
    "ceil",
    "changes",
    "clamp",
    "clamp_max",
    "clamp_min",
    "count_over_time",
    "day_of_month",
    "day_of_week",
    "day_of_year",
    "days_in_month",
    "delta",
    "deriv",
    "exp",
    "floor",
    "histogram_avg",
    "histogram_count",
    "histogram_fraction",
    "histogram_quantile",
    "histogram_stddev",
    "histogram_stdvar",
    "histogram_sum",
    "hour",
    "idelta",
    "increase",
    "irate",
    "label_join",
    "label_replace",
    "last_over_time",
    "ln",
    "log10",
    "log2",
    "max_over_time",
    "min_over_time",
    "minute",
    "month",
    "predict_linear",
    "present_over_time",
    "quantile_over_time",
    "rate",
    "resets",
    "round",
    "scalar",
    "sgn",
    "sort",
    "sort_by_label",
    "sort_by_label_desc",
    "sort_desc",
    "sqrt",
    "stddev_over_time",
    "stdvar_over_time",
    "sum_over_time",
    "time",
    "timestamp",
    "vector",
    "year",
];

const OPERATORS: [(&str, u8); 11] = [
    ("==", 3),
    ("!=", 3),
    (">=", 3),
    ("<=", 3),
    (">", 3),
    ("<", 3),
    ("+", 4),
    ("-", 4),
    ("*", 5),
    ("/", 5),
    ("%", 5),
];
const WORD_OPERATORS: [(&str, u8); 4] = [("or", 1), ("and", 2), ("unless", 2), ("atan2", 5)];
const POWER: (&str, u8) = ("^", 6);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Labels {
    keyword: &'static str,
    names: Vec<String>,
}

impl std::fmt::Display for Labels {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} ({})", self.keyword, self.names.join(", "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Window {
    range_ms: u64,
    step_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Expr {
    Number(String),
    Text(String),
    Selector { matchers: Vec<crate::scope::Matcher>, window: Option<Window>, offset_ms: u64 },
    Subquery { inner: Box<Self>, window: Window, offset_ms: u64 },
    Unary { sign: &'static str, inner: Box<Self> },
    Binary { operator: &'static str, modifiers: Vec<String>, sides: Box<(Self, Self)> },
    Call { name: &'static str, grouping: Option<Labels>, arguments: Vec<Self> },
}

struct Scoped<'a> {
    expr: &'a Expr,
    scope: &'a crate::scope::Matcher,
}

impl<'a> Scoped<'a> {
    const fn of(&self, expr: &'a Expr) -> Self {
        Self { expr, scope: self.scope }
    }
}

fn write_offset(
    formatter: &mut std::fmt::Formatter<'_>,
    offset_ms: u64,
) -> Result<(), std::fmt::Error> {
    if offset_ms > 0 {
        write!(formatter, " offset {offset_ms}ms")?;
    }
    Ok(())
}

impl std::fmt::Display for Scoped<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.expr {
            Expr::Number(text) => formatter.write_str(text),
            Expr::Text(value) => formatter.write_str(&crate::scope::lex::quote(value)),
            Expr::Selector { matchers, window, offset_ms } => {
                let others = matchers.iter().filter(|matcher| *matcher != self.scope);
                let all = std::iter::once(self.scope).chain(others);
                write!(formatter, "{{{}}}", crate::scope::join(all, ", "))?;
                if let Some(window) = window {
                    write!(formatter, "[{}ms]", window.range_ms)?;
                }
                write_offset(formatter, *offset_ms)
            },
            Expr::Subquery { inner, window, offset_ms } => {
                let step_ms = window.step_ms.unwrap_or(SUBQUERY_STEP_DEFAULT_MS);
                write!(formatter, "({})[{}ms:{step_ms}ms]", self.of(inner), window.range_ms)?;
                write_offset(formatter, *offset_ms)
            },
            Expr::Unary { sign, inner } => write!(formatter, "{sign}({})", self.of(inner)),
            Expr::Binary { operator, modifiers, sides } => {
                write!(formatter, "({}) {operator} ", self.of(&sides.0))?;
                for modifier in modifiers {
                    write!(formatter, "{modifier} ")?;
                }
                write!(formatter, "({})", self.of(&sides.1))
            },
            Expr::Call { name, grouping, arguments } => {
                formatter.write_str(name)?;
                if let Some(grouping) = grouping {
                    write!(formatter, " {grouping} ")?;
                }
                let arguments = arguments.iter().map(|argument| self.of(argument));
                write!(formatter, "({})", crate::scope::join(arguments, ", "))
            },
        }
    }
}

struct Parser<'a> {
    cursor: crate::scope::lex::Cursor<'a>,
    nodes: usize,
    selectors: usize,
    depth: usize,
}

const fn starts_metric(character: char) -> bool {
    crate::scope::lex::starts_name(character) || character == ':'
}

const fn continues_metric(character: char) -> bool {
    crate::scope::lex::continues_name(character) || character == ':'
}

impl Parser<'_> {
    fn count_node(&mut self) -> Result<(), crate::scope::Refused> {
        self.nodes += 1;
        if self.nodes > NODES_MAX {
            return Err(crate::scope::Refused::new(format!(
                "the query has over {NODES_MAX} parts"
            )));
        }
        Ok(())
    }

    fn peek_keyword(&self, keyword: &str) -> Option<&str> {
        self.cursor
            .peek_word(starts_metric, continues_metric)
            .filter(|word| word.eq_ignore_ascii_case(keyword))
    }

    fn take_keyword(&mut self, keyword: &str) -> bool {
        let Some(length) = self.peek_keyword(keyword).map(str::len) else {
            return false;
        };
        let word = &self.cursor.rest()[..length];
        self.cursor.take_word(word);
        true
    }

    fn operator(&self) -> Option<(&'static str, u8, bool)> {
        let rest = self.cursor.rest();
        if rest.starts_with("=~") || rest.starts_with("!~") {
            return None;
        }
        let symbols = OPERATORS.into_iter().chain([POWER]);
        if let Some((symbol, rank)) = symbols.into_iter().find(|(found, _)| rest.starts_with(found))
        {
            return Some((symbol, rank, false));
        }
        WORD_OPERATORS
            .into_iter()
            .find(|(word, _)| self.peek_keyword(word).is_some())
            .map(|(word, rank)| (word, rank, true))
    }

    fn expression(&mut self, rank_min: u8) -> Result<Expr, crate::scope::Refused> {
        self.depth += 1;
        if self.depth > crate::scope::DEPTH_MAX {
            return Err(crate::scope::Refused::new(format!(
                "the query nests over {} deep",
                crate::scope::DEPTH_MAX
            )));
        }
        let mut left = self.unary()?;
        while let Some((operator, rank, is_word)) = self.operator() {
            if rank < rank_min {
                break;
            }
            if is_word {
                assert!(self.take_keyword(operator));
            } else {
                self.cursor.expect(operator)?;
            }
            let modifiers = self.modifiers()?;
            let is_power = operator == POWER.0;
            let right = self.expression(if is_power { rank } else { rank + 1 })?;
            self.count_node()?;
            left = Expr::Binary { operator, modifiers, sides: Box::new((left, right)) };
        }
        self.depth -= 1;
        Ok(left)
    }

    fn modifiers(&mut self) -> Result<Vec<String>, crate::scope::Refused> {
        let mut modifiers = Vec::new();
        if self.take_keyword("bool") {
            modifiers.push("bool".to_owned());
        }
        for keyword in ["on", "ignoring"] {
            if self.take_keyword(keyword) {
                let names = self.label_names()?;
                modifiers.push(Labels { keyword, names }.to_string());
                for keyword in ["group_left", "group_right"] {
                    if self.take_keyword(keyword) {
                        let has_names = self.cursor.rest().starts_with('(');
                        let names = if has_names { self.label_names()? } else { Vec::new() };
                        modifiers.push(Labels { keyword, names }.to_string());
                        break;
                    }
                }
                break;
            }
        }
        Ok(modifiers)
    }

    fn label_names(&mut self) -> Result<Vec<String>, crate::scope::Refused> {
        self.cursor.expect("(")?;
        let mut names = Vec::new();
        while !self.cursor.take(")") {
            names.push(self.label_name()?);
            if !self.cursor.take(",") {
                self.cursor.expect(")")?;
                break;
            }
        }
        Ok(names)
    }

    fn label_name(&mut self) -> Result<String, crate::scope::Refused> {
        let found = self
            .cursor
            .peek_word(crate::scope::lex::starts_name, crate::scope::lex::continues_name)
            .ok_or_else(|| self.cursor.unexpected("a label name"))?;
        Ok(self.cursor.take_word(found).to_owned())
    }

    fn unary(&mut self) -> Result<Expr, crate::scope::Refused> {
        if let Some(sign) = self.cursor.take_symbol(&["-", "+"]) {
            let inner = Box::new(self.expression(POWER.1)?);
            self.count_node()?;
            return Ok(Expr::Unary { sign, inner });
        }
        let primary = self.primary()?;
        self.count_node()?;
        self.postfix(primary)
    }

    fn primary(&mut self) -> Result<Expr, crate::scope::Refused> {
        if self.cursor.take("(") {
            let inner = self.expression(0)?;
            self.cursor.expect(")")?;
            return Ok(inner);
        }
        if let Some(text) = self.cursor.string(&QUOTES)? {
            return Ok(Expr::Text(text));
        }
        if self.cursor.rest().starts_with('{') {
            return self.selector(None);
        }
        if self.cursor.rest().starts_with(|found: char| found.is_ascii_digit() || found == '.') {
            return self.number();
        }
        let word = self
            .cursor
            .peek_word(starts_metric, continues_metric)
            .ok_or_else(|| self.cursor.unexpected("an expression"))?;
        self.word(word.to_owned())
    }

    fn word(&mut self, word: String) -> Result<Expr, crate::scope::Refused> {
        let lower = word.to_ascii_lowercase();
        if KEYWORDS.contains(&lower.as_str()) {
            return Err(self.cursor.unexpected("an expression"));
        }
        self.cursor.take_word(&word);
        if matches!(lower.as_str(), "inf" | "nan") {
            return Ok(Expr::Number(lower));
        }
        if let Some(name) = AGGREGATIONS.into_iter().find(|name| *name == lower) {
            let before = self.grouping()?;
            if before.is_some() || self.cursor.rest().starts_with('(') {
                let arguments = self.arguments()?;
                let grouping = match before {
                    Some(before) => Some(before),
                    None => self.grouping()?,
                };
                return Ok(Expr::Call { name, grouping, arguments });
            }
        }
        if self.cursor.rest().starts_with('(') {
            let name = FUNCTIONS.into_iter().find(|name| *name == word).ok_or_else(|| {
                crate::scope::Refused::new(format!("the function {word:?} isn't allowed"))
            })?;
            let arguments = self.arguments()?;
            return Ok(Expr::Call { name, grouping: None, arguments });
        }
        self.selector(Some(word))
    }

    fn grouping(&mut self) -> Result<Option<Labels>, crate::scope::Refused> {
        for keyword in ["by", "without"] {
            if self.take_keyword(keyword) {
                return Ok(Some(Labels { keyword, names: self.label_names()? }));
            }
        }
        Ok(None)
    }

    fn arguments(&mut self) -> Result<Vec<Expr>, crate::scope::Refused> {
        self.cursor.expect("(")?;
        let mut arguments = Vec::new();
        if self.cursor.take(")") {
            return Ok(arguments);
        }
        loop {
            arguments.push(self.expression(0)?);
            if !self.cursor.take(",") {
                break;
            }
        }
        self.cursor.expect(")")?;
        Ok(arguments)
    }

    fn selector(&mut self, name: Option<String>) -> Result<Expr, crate::scope::Refused> {
        self.selectors += 1;
        if self.selectors > SELECTORS_MAX {
            return Err(crate::scope::Refused::new(format!(
                "the query has over {SELECTORS_MAX} selectors"
            )));
        }
        let mut matchers = Vec::new();
        if let Some(name) = name {
            matchers.push(crate::scope::Matcher::new(
                "__name__",
                crate::scope::MatchOp::Equal,
                name,
            ));
        }
        if self.cursor.rest().starts_with('{') {
            let found = crate::scope::logql::matchers(&mut self.cursor, &QUOTES)?;
            let reserved = |matcher: &&crate::scope::Matcher| {
                matcher.label.starts_with("__") && matcher.label != "__name__"
            };
            if let Some(matcher) = found.iter().find(reserved) {
                return Err(crate::scope::Refused::new(format!(
                    "the label {:?} is reserved",
                    matcher.label
                )));
            }
            matchers.extend(found);
        }
        Ok(Expr::Selector { matchers, window: None, offset_ms: 0 })
    }

    fn number(&mut self) -> Result<Expr, crate::scope::Refused> {
        let rest = self.cursor.rest();
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let whole = digits(rest);
        let mut end = whole;
        let mut fraction = 0;
        if rest[end..].starts_with('.') {
            fraction = digits(&rest[end + 1..]);
            end += 1 + fraction;
        }
        if whole + fraction > 0 && rest[end..].starts_with(['e', 'E']) {
            let sign = usize::from(rest[end + 1..].starts_with(['+', '-']));
            let exponent = digits(&rest[end + 1 + sign..]);
            if exponent > 0 {
                end += 1 + sign + exponent;
            }
        }
        let runs_on = rest[end..].starts_with(|next: char| continues_metric(next) || next == '.');
        if whole + fraction == 0 || runs_on {
            return Err(self.cursor.unexpected("a decimal number"));
        }
        Ok(Expr::Number(self.cursor.take_word(&rest[..end]).to_owned()))
    }

    fn postfix(&mut self, mut expr: Expr) -> Result<Expr, crate::scope::Refused> {
        loop {
            if self.cursor.take("[") {
                expr = self.window(expr)?;
            } else if matches!(expr, Expr::Selector { window: None, offset_ms: 0, .. })
                && self.peek_keyword("offset").is_some()
            {
                let found = self.offset()?;
                if let Expr::Selector { offset_ms, .. } = &mut expr {
                    *offset_ms = found;
                }
            } else {
                break;
            }
        }
        if self.cursor.rest().starts_with('@') {
            return Err(crate::scope::Refused::new("the @ modifier isn't allowed"));
        }
        Ok(expr)
    }

    fn window(&mut self, expr: Expr) -> Result<Expr, crate::scope::Refused> {
        let range_ms = self.duration()?;
        let is_subquery = self.cursor.take(":");
        let step_ms = if is_subquery && !self.cursor.rest().starts_with(']') {
            Some(self.duration()?)
        } else {
            None
        };
        self.cursor.expect("]")?;
        self.count_node()?;
        let window = Window { range_ms, step_ms };
        match expr {
            inner if is_subquery => {
                let offset_ms = self.offset()?;
                Ok(Expr::Subquery { inner: Box::new(inner), window, offset_ms })
            },
            Expr::Selector { matchers, window: None, offset_ms: 0 } => {
                let offset_ms = self.offset()?;
                Ok(Expr::Selector { matchers, window: Some(window), offset_ms })
            },
            _ => Err(crate::scope::Refused::new("a range like [5m] goes right after a selector")),
        }
    }

    fn offset(&mut self) -> Result<u64, crate::scope::Refused> {
        if self.take_keyword("offset") { self.duration() } else { Ok(0) }
    }

    fn duration(&mut self) -> Result<u64, crate::scope::Refused> {
        let wanted = "a duration like 5m";
        let text = self
            .cursor
            .peek_word(|first| first.is_ascii_digit(), |next| next.is_ascii_alphanumeric())
            .ok_or_else(|| self.cursor.unexpected(wanted))?;
        let total = duration_ms(text).ok_or_else(|| self.cursor.unexpected(wanted))?;
        self.cursor.take_word(text);
        Ok(total)
    }
}

pub(super) fn duration_ms(text: &str) -> Option<u64> {
    const UNITS: [(&str, u64); 7] = [
        ("y", 365 * DAY_MS),
        ("w", 7 * DAY_MS),
        ("d", DAY_MS),
        ("h", 60 * 60 * 1_000),
        ("ms", 1),
        ("m", 60 * 1_000),
        ("s", 1_000),
    ];
    let mut rest = text;
    let mut total = 0_u64;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let amount: u64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, unit_ms) = UNITS.into_iter().find(|(unit, _)| rest.starts_with(unit))?;
        rest = &rest[unit.len()..];
        total = total.checked_add(amount.checked_mul(unit_ms)?)?;
    }
    (total > 0).then_some(total)
}

fn lookback_ms(
    expr: &Expr,
    evaluated_ms: u64,
    subqueries: usize,
) -> Result<u64, crate::scope::Refused> {
    Ok(match expr {
        Expr::Number(_) | Expr::Text(_) => 0,
        Expr::Selector { window, offset_ms, .. } => {
            offset_ms.saturating_add(window.as_ref().map_or(0, |window| window.range_ms))
        },
        Expr::Subquery { inner, window, offset_ms } => {
            if subqueries == SUBQUERIES_NESTED_MAX {
                return Err(crate::scope::Refused::new(format!(
                    "the query nests over {SUBQUERIES_NESTED_MAX} subqueries"
                )));
            }
            let step_ms = window.step_ms.unwrap_or(SUBQUERY_STEP_DEFAULT_MS);
            let inner_ms = evaluated_ms.saturating_add(window.range_ms);
            if inner_ms / step_ms > SUBQUERY_POINTS_MAX {
                return Err(crate::scope::Refused::new(format!(
                    "a subquery has over {SUBQUERY_POINTS_MAX} points across the window: use a \
                     larger step or a shorter window"
                )));
            }
            lookback_ms(inner, inner_ms, subqueries + 1)?
                .saturating_add(window.range_ms)
                .saturating_add(*offset_ms)
        },
        Expr::Unary { inner, .. } => lookback_ms(inner, evaluated_ms, subqueries)?,
        Expr::Binary { sides, .. } => {
            let left_ms = lookback_ms(&sides.0, evaluated_ms, subqueries)?;
            left_ms.max(lookback_ms(&sides.1, evaluated_ms, subqueries)?)
        },
        Expr::Call { arguments, .. } => {
            let mut most = 0;
            for argument in arguments {
                most = lookback_ms(argument, evaluated_ms, subqueries)?.max(most);
            }
            most
        },
    })
}

pub(super) fn scope(
    query: &str,
    scope: &crate::scope::Matcher,
    window_seconds: u32,
) -> Result<String, crate::scope::Refused> {
    let expr = parsed(query)?;
    if lookback_ms(&expr, u64::from(window_seconds) * 1_000, 0)? > LOOKBACK_MAX_DAYS * DAY_MS {
        return Err(crate::scope::Refused::new(format!(
            "the ranges and offsets in the query reach over {LOOKBACK_MAX_DAYS} days back"
        )));
    }
    Ok(Scoped { expr: &expr, scope }.to_string())
}

fn parsed(query: &str) -> Result<Expr, crate::scope::Refused> {
    let cursor = crate::scope::lex::Cursor::new(query)?;
    let mut parser = Parser { cursor, nodes: 0, selectors: 0, depth: 0 };
    let expr = parser.expression(0)?;
    if !parser.cursor.is_done() {
        return Err(parser.cursor.unexpected("the end of the query"));
    }
    Ok(expr)
}

pub(super) fn lookback(query: &str) -> Result<std::time::Duration, crate::scope::Refused> {
    lookback_ms(&parsed(query)?, 0, 0).map(std::time::Duration::from_millis)
}

fn joined(parts: impl IntoIterator<Item = Option<String>>, operator: &str) -> Option<String> {
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    let first = parts.first()?;
    if parts.len() == 1 {
        return Some(first.clone());
    }
    let wrapped = parts.iter().map(|part| format!("({part})"));
    Some(wrapped.collect::<Vec<_>>().join(&format!(" {operator} on () ")))
}

fn alive(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Number(_) | Expr::Text(_) => None,
        Expr::Selector { matchers, .. } => {
            let kept = crate::scope::without_conditions(matchers);
            let is_empty = kept.iter().all(|matcher| matcher.value.is_empty());
            (!is_empty).then(|| format!("count({{{}}})", crate::scope::join(kept, ", ")))
        },
        Expr::Subquery { inner, .. } | Expr::Unary { inner, .. } => alive(inner),
        Expr::Binary { operator, sides, .. } => {
            let sides = [alive(&sides.0), alive(&sides.1)];
            joined(sides, if *operator == "or" { "or" } else { "and" })
        },
        Expr::Call { arguments, .. } => joined(arguments.iter().map(alive), "and"),
    }
}

pub(super) fn reports(query: &str) -> Result<Option<String>, crate::scope::Refused> {
    Ok(alive(&parsed(query)?))
}
