pub const CELL_CHARS_MAX: usize = 256;
pub const COLUMNS_MAX: usize = 32;
pub const RESULT_BYTES_MAX: usize = 65_536;
pub const MASKED: &str = "[MASKED]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Number,
    Boolean,
    Time,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin<'a> {
    Computed,
    Column { schema: &'a str, table: &'a str, column: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    Shown,
    Masked,
}

#[must_use]
pub fn showing(
    postgres: &crate::config::Postgres,
    reviewed: &[String],
    name: &str,
    kind: Kind,
    origin: Origin<'_>,
) -> Showing {
    let shown = match origin {
        _ if reviewed.iter().any(|column| column == name) => true,
        Origin::Column { schema, table, column } => postgres.shows(schema, table, column),
        Origin::Computed => match kind {
            Kind::Number | Kind::Boolean | Kind::Time => true,
            Kind::Other => false,
        },
    };
    if shown { Showing::Shown } else { Showing::Masked }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows {
    pub columns: Vec<String>,
    pub masked: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub redacted: usize,
    pub bytes: usize,
    pub cut: bool,
}

#[must_use]
pub fn clipped(text: &str, chars_max: usize) -> String {
    match text.char_indices().nth(chars_max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[must_use]
pub fn shape(
    columns: Vec<(String, Showing)>,
    found: Vec<Vec<Option<String>>>,
    rows_max: usize,
) -> Rows {
    let mut rows = Vec::with_capacity(found.len().min(rows_max));
    let mut redacted = 0;
    let mut bytes = 0;
    let mut cut = found.len() > rows_max;
    for row in found.into_iter().take(rows_max) {
        assert_eq!(row.len(), columns.len());
        let mut hidden = 0;
        let row: Vec<Option<String>> = columns
            .iter()
            .zip(row)
            .map(|((name, showing), cell)| {
                let cell = cell?;
                if *showing == Showing::Masked {
                    return Some(MASKED.to_owned());
                }
                let clean = sentinel::redact::redact_named(name, &cell);
                hidden += clean.count;
                Some(clipped(&clean.text, CELL_CHARS_MAX))
            })
            .collect();
        let size: usize = row.iter().map(|cell| cell.as_ref().map_or(4, String::len)).sum();
        if bytes + size > RESULT_BYTES_MAX {
            cut = true;
            break;
        }
        bytes += size;
        redacted += hidden;
        rows.push(row);
    }
    let masked = columns
        .iter()
        .filter(|(_, showing)| *showing == Showing::Masked)
        .map(|(name, _)| name.clone())
        .collect();
    let columns = columns.into_iter().map(|(name, _)| name).collect();
    Rows { columns, masked, rows, redacted, bytes, cut }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoValueColumn;

impl std::fmt::Display for NoValueColumn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the query's value column is missing, masked or not a number")
    }
}

impl std::error::Error for NoValueColumn {}

pub fn breaching_rows(
    rows: &Rows,
    value: &str,
    threshold: crate::config::Threshold,
) -> Result<Vec<usize>, NoValueColumn> {
    let at = rows.columns.iter().position(|column| column == value).ok_or(NoValueColumn)?;
    let mut breaching = Vec::new();
    for (index, row) in rows.rows.iter().enumerate() {
        let Some(cell) = &row[at] else {
            continue;
        };
        let number: f64 = cell.parse().map_err(|_| NoValueColumn)?;
        if threshold.breaches(number) {
            breaching.push(index);
        }
    }
    Ok(breaching)
}

#[must_use]
pub fn breaching_series(
    latest: impl IntoIterator<Item = Option<f64>>,
    threshold: crate::config::Threshold,
) -> Vec<usize> {
    latest
        .into_iter()
        .enumerate()
        .filter(|(_, value)| value.is_some_and(|value| threshold.breaches(value)))
        .map(|(index, _)| index)
        .collect()
}

#[must_use]
pub fn breaching_lines(count: u16, threshold: crate::config::Threshold) -> bool {
    threshold.breaches(f64::from(count))
}
