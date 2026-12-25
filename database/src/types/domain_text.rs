pub const CONFIG_TOML_BYTES_MAX: usize = 262_144;
pub const SUMMARY_MARKDOWN_BYTES_MAX: usize = 65_535;
pub const ANNOTATION_CONTEXT_MAX_LEN: usize = 128;
pub const ANNOTATION_MARKDOWN_BYTES_MAX: usize = 1_048_576;
pub const GITHUB_LOGIN_MAX_LEN: usize = 39;
pub const GITHUB_REPO_NAME_MAX_LEN: usize = 100;
pub const GIT_REF_NAME_MAX_LEN: usize = 255;
pub const JOB_NAME_MAX_LEN: usize = 128;
pub const PULL_REQUEST_AUTHOR_MAX_LEN: usize = 128;
pub const PULL_REQUEST_GHOST_AUTHOR: &str = "ghost";
const WORKER_BUILD_MIN_LEN: usize = 8;
const WORKER_BUILD_MAX_LEN: usize = 64;

const _: () = assert!(CONFIG_TOML_BYTES_MAX == 262_144);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainTextError {
    domain: &'static str,
    reason: &'static str,
}

impl DomainTextError {
    #[must_use]
    pub const fn new(domain: &'static str, reason: &'static str) -> Self {
        Self { domain, reason }
    }

    #[must_use]
    pub const fn reason(&self) -> &'static str {
        self.reason
    }
}

impl std::fmt::Display for DomainTextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.domain, self.reason)
    }
}

impl std::error::Error for DomainTextError {}

macro_rules! validated_text_domain {
    ($name:ident as $domain:literal over $sql:ident, check: $check:path) => {
        #[derive(
            Debug,
            Clone,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            diesel::expression::AsExpression,
            diesel::deserialize::FromSqlRow,
        )]
        #[diesel(sql_type = crate::schema::sql_types::$sql)]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl TryFrom<&str> for $name {
            type Error = crate::types::DomainTextError;

            fn try_from(text: &str) -> Result<Self, Self::Error> {
                Self::try_from(text.to_owned())
            }
        }

        impl TryFrom<String> for $name {
            type Error = crate::types::DomainTextError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                if let Err(reason) = $check(&text) {
                    return Err(crate::types::DomainTextError::new($domain, reason));
                }
                Ok(Self(text))
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::types::DomainTextError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::try_from(text.to_owned())
            }
        }

        impl diesel::serialize::ToSql<crate::schema::sql_types::$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
                    self.0.as_str(),
                    &mut out.reborrow(),
                )
            }
        }

        impl diesel::deserialize::FromSql<crate::schema::sql_types::$sql, diesel::pg::Pg>
            for $name
        {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::try_from(text).map_err(Into::into)
            }
        }
    };
}

pub(crate) use validated_text_domain;

fn check_github_login(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > GITHUB_LOGIN_MAX_LEN || value.contains("--") {
        return Err("must be 1..=39 ASCII alphanumerics or single hyphens");
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return Err("must start and end with an ASCII alphanumeric");
    }
    if !bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-') {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_github_actor(value: &str) -> Result<(), &'static str> {
    let base = value.strip_suffix("[bot]").unwrap_or(value);
    check_github_login(base)
}

fn check_github_repo_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > GITHUB_REPO_NAME_MAX_LEN {
        return Err("must be 1..=100 bytes");
    }
    if value == "." || value == ".." {
        return Err("must not be '.' or '..'");
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_git_ref_name(value: &str) -> Result<(), &'static str> {
    let Some(rest) = value.strip_prefix("refs/") else {
        return Err("must start with 'refs/'");
    };
    if rest.is_empty() || value.len() > GIT_REF_NAME_MAX_LEN {
        return Err("must be 6..=255 bytes");
    }
    if value.contains("..") || value.contains("//") || value.ends_with('/') {
        return Err("contains forbidden ref sequence");
    }
    if !rest
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'/' | b'-'))
    {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_job_name(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > JOB_NAME_MAX_LEN {
        return Err("must be 1..=128 bytes");
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err("must start with an ASCII alphanumeric");
    }
    if !bytes.iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'-')
    }) {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_config_toml(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > CONFIG_TOML_BYTES_MAX {
        return Err("must be 1..=262144 bytes");
    }
    if value.contains('\0') {
        return Err("must not contain NUL bytes");
    }
    Ok(())
}

fn check_summary_markdown(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > SUMMARY_MARKDOWN_BYTES_MAX {
        return Err("must be 1..=65535 bytes");
    }
    if value.contains('\0') {
        return Err("must not contain NUL bytes");
    }
    Ok(())
}

fn check_annotation_context(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > ANNOTATION_CONTEXT_MAX_LEN {
        return Err("must be 1..=128 bytes");
    }
    if !value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'-')
    }) {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_annotation_markdown(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > ANNOTATION_MARKDOWN_BYTES_MAX {
        return Err("must be 1..=1048576 bytes");
    }
    if value.contains('\0') {
        return Err("must not contain NUL bytes");
    }
    Ok(())
}

fn check_pull_request_author(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > PULL_REQUEST_AUTHOR_MAX_LEN {
        return Err("must be 1..=128 bytes");
    }
    if !value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'[' | b']' | b'-')
    }) {
        return Err("contains invalid characters");
    }
    Ok(())
}

fn check_worker_build(value: &str) -> Result<(), &'static str> {
    if value.len() < WORKER_BUILD_MIN_LEN || value.len() > WORKER_BUILD_MAX_LEN {
        return Err("must be 8..=64 bytes");
    }
    if !value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()) {
        return Err("must hold only lowercase ASCII letters and digits");
    }
    Ok(())
}

validated_text_domain!(GithubLogin as "github_login" over GithubLogin, check: check_github_login);
validated_text_domain!(GithubActor as "github_actor" over GithubActor, check: check_github_actor);
validated_text_domain!(
    PullRequestAuthor as "pull_request_author" over PullRequestAuthor,
    check: check_pull_request_author
);

impl PullRequestAuthor {
    #[must_use]
    pub fn ghost() -> Self {
        Self::try_from(PULL_REQUEST_GHOST_AUTHOR)
            .unwrap_or_else(|_| unreachable!("PULL_REQUEST_GHOST_AUTHOR is valid"))
    }
}
validated_text_domain!(
    GithubRepoName as "github_repo_name" over GithubRepoName,
    check: check_github_repo_name
);
validated_text_domain!(GitRefName as "git_ref_name" over GitRefName, check: check_git_ref_name);
validated_text_domain!(JobName as "job_name" over JobName, check: check_job_name);
validated_text_domain!(ConfigToml as "config_toml" over CiConfigToml, check: check_config_toml);
validated_text_domain!(
    SummaryMarkdown as "summary_markdown" over CiSummaryMarkdown,
    check: check_summary_markdown
);
validated_text_domain!(WorkerBuild as "worker_build" over WorkerBuild, check: check_worker_build);
validated_text_domain!(
    AnnotationContext as "annotation_context" over AnnotationContext,
    check: check_annotation_context
);
validated_text_domain!(
    AnnotationMarkdown as "annotation_markdown" over AnnotationMarkdown,
    check: check_annotation_markdown
);

#[cfg(test)]
mod tests {
    #[test]
    fn config_toml_accepts_up_to_262144_bytes_without_nul() {
        let one: crate::types::domain_text::ConfigToml = "a".parse().unwrap();
        assert_eq!(one.as_str(), "a");

        let above_legacy_limit = "x".repeat(100_000);
        let parsed_large =
            crate::types::domain_text::ConfigToml::try_from(above_legacy_limit.clone()).unwrap();
        assert_eq!(parsed_large.as_str(), above_legacy_limit.as_str());

        let exact_max = "b".repeat(crate::types::domain_text::CONFIG_TOML_BYTES_MAX);
        let parsed_max = crate::types::domain_text::ConfigToml::try_from(exact_max).unwrap();
        assert_eq!(parsed_max.as_str().len(), 262_144);

        let too_large = "c".repeat(crate::types::domain_text::CONFIG_TOML_BYTES_MAX + 1);
        assert!(crate::types::domain_text::ConfigToml::try_from(too_large).is_err());
        assert!(crate::types::domain_text::ConfigToml::try_from(String::new()).is_err());
        assert!(crate::types::domain_text::ConfigToml::try_from("a\0b".to_owned()).is_err());
    }
}
