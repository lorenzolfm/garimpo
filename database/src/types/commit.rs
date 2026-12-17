pub const COMMIT_DIGITS: usize = 40;
pub const COMMIT_PREFIX_MIN_DIGITS: usize = 4;

const _: () = assert!(COMMIT_DIGITS == 40);
const _: () = assert!(COMMIT_PREFIX_MIN_DIGITS >= 1);
const _: () = assert!(COMMIT_PREFIX_MIN_DIGITS <= COMMIT_DIGITS);

impl diesel::sql_types::SqlOrd for crate::schema::sql_types::GitCommit {}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::GitCommit)]
pub struct Commit([u8; COMMIT_DIGITS]);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CommitPrefix(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotACommit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotACommitPrefix;

impl std::fmt::Display for NotACommit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a commit is {COMMIT_DIGITS} lowercase hex digits")
    }
}

impl std::error::Error for NotACommit {}

impl std::fmt::Display for NotACommitPrefix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "a commit prefix is {COMMIT_PREFIX_MIN_DIGITS}..={COMMIT_DIGITS} lowercase hex digits",
        )
    }
}

impl std::error::Error for NotACommitPrefix {}

impl CommitPrefix {
    pub fn new(text: &str) -> Result<Self, NotACommitPrefix> {
        let len = text.len();
        if !(COMMIT_PREFIX_MIN_DIGITS..=COMMIT_DIGITS).contains(&len) {
            return Err(NotACommitPrefix);
        }
        if !text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(NotACommitPrefix);
        }
        Ok(Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn exact(&self) -> Option<Commit> {
        self.0.as_bytes().first_chunk::<COMMIT_DIGITS>().copied().map(Commit)
    }

    #[must_use]
    pub fn range(&self) -> (Commit, Commit) {
        let bytes = self.0.as_bytes();
        assert!(bytes.len() >= COMMIT_PREFIX_MIN_DIGITS);
        assert!(bytes.len() <= COMMIT_DIGITS);
        let mut lower = [b'0'; COMMIT_DIGITS];
        let mut upper = [b'f'; COMMIT_DIGITS];
        lower[..bytes.len()].copy_from_slice(bytes);
        upper[..bytes.len()].copy_from_slice(bytes);
        assert!(lower <= upper);
        (Commit(lower), Commit(upper))
    }
}

impl std::fmt::Display for CommitPrefix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for CommitPrefix {
    type Err = NotACommitPrefix;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::new(text)
    }
}

impl TryFrom<&str> for CommitPrefix {
    type Error = NotACommitPrefix;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl TryFrom<String> for CommitPrefix {
    type Error = NotACommitPrefix;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(&text)
    }
}

impl Commit {
    pub const fn new(text: &str) -> Result<Self, NotACommit> {
        if text.len() != COMMIT_DIGITS {
            return Err(NotACommit);
        }
        let Some(digits) = text.as_bytes().first_chunk::<COMMIT_DIGITS>() else {
            return Err(NotACommit);
        };
        let mut index = 0;
        while index < COMMIT_DIGITS {
            if !matches!(digits[index], b'0'..=b'9' | b'a'..=b'f') {
                return Err(NotACommit);
            }
            index += 1;
        }
        Ok(Self(*digits))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        #[expect(clippy::expect_used, reason = "a commit's digits are ASCII")]
        std::str::from_utf8(&self.0).expect("a commit's digits are ASCII")
    }
}

impl std::ops::Deref for Commit {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl std::fmt::Display for Commit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for Commit {
    type Err = NotACommit;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::new(text)
    }
}

impl TryFrom<&str> for Commit {
    type Error = NotACommit;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl TryFrom<String> for Commit {
    type Error = NotACommit;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(&text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::GitCommit, diesel::pg::Pg> for Commit {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::GitCommit, diesel::pg::Pg> for Commit {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::new(&text).map_err(|error| format!("a git_commit that {error}").into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepts_40_lowercase_hex_digits_and_refuses_others() {
        let valid = "0123456789abcdef0123456789abcdef01234567";
        let commit: crate::types::commit::Commit = valid.parse().unwrap();
        assert_eq!(commit.as_str(), valid);
        assert_eq!(&*commit, valid);
        assert_eq!(commit.to_string(), valid);
        assert_eq!(crate::types::commit::Commit::try_from(valid), Ok(commit));
        assert_eq!(crate::types::commit::Commit::try_from(valid.to_owned()), Ok(commit));

        for invalid in [
            "",
            "0123456789abcdef0123456789abcdef0123456",
            "0123456789abcdef0123456789abcdef012345678",
            "0123456789ABCDEF0123456789abcdef01234567",
            "0123456789abcdef0123456789abcdef0123456g",
        ] {
            assert_eq!(
                invalid.parse::<crate::types::commit::Commit>(),
                Err(crate::types::commit::NotACommit),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn commit_prefix_accepts_4_to_40_hex_digits_and_computes_exact_or_range() {
        let short: crate::types::commit::CommitPrefix = "a1b2c3d".parse().unwrap();
        assert_eq!(short.as_str(), "a1b2c3d");
        assert_eq!(short.exact(), None);
        let (lower, upper) = short.range();
        assert_eq!(lower.as_str(), "a1b2c3d000000000000000000000000000000000");
        assert_eq!(upper.as_str(), "a1b2c3dfffffffffffffffffffffffffffffffff");

        let minimum = super::CommitPrefix::new("ffff").unwrap();
        let (lower, upper) = minimum.range();
        assert_eq!(lower.as_str(), "ffff000000000000000000000000000000000000");
        assert_eq!(upper.as_str(), "ffffffffffffffffffffffffffffffffffffffff");
        assert_eq!(minimum.exact(), None);

        let full_text = "0123456789abcdef0123456789abcdef01234567";
        let full: crate::types::commit::CommitPrefix = full_text.parse().unwrap();
        let exact = full_text.parse().unwrap();
        assert_eq!(full.exact(), Some(exact));
        assert_eq!(full.range(), (exact, exact));

        for invalid in
            ["", "a", "a1b", "a1b2g", "A1B2C3D", "0123456789abcdef0123456789abcdef012345678"]
        {
            assert_eq!(
                invalid.parse::<crate::types::commit::CommitPrefix>(),
                Err(crate::types::commit::NotACommitPrefix),
                "{invalid:?}"
            );
        }
    }
}
