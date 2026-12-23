mod directory;
mod github;
mod postgres;
mod site;

pub mod fixtures;

pub use self::directory::LoadError;
pub use self::directory::Loaded;
pub use self::directory::load;

pub const PAGESPEED_URL: &str = "https://www.googleapis.com";

pub struct Connector {
    tls: std::sync::Mutex<crate::github::client::SharedTls>,
    github: Option<std::sync::Arc<crate::github::client::Client>>,
    pagespeed_url: String,
    databases: postgres::Turns,
}

impl Connector {
    #[must_use]
    pub fn new(
        tls: crate::github::client::SharedTls,
        github: Option<std::sync::Arc<crate::github::client::Client>>,
    ) -> Self {
        Self {
            tls: std::sync::Mutex::new(tls),
            github,
            pagespeed_url: PAGESPEED_URL.to_owned(),
            databases: postgres::Turns::default(),
        }
    }

    #[must_use]
    pub fn with_pagespeed_url(mut self, url: &str) -> Self {
        url.clone_into(&mut self.pagespeed_url);
        self
    }
}

impl features::integrations::Reader for Connector {
    fn database<'a>(
        &'a self,
        postgres: &'a integrations::config::Postgres,
        ask: features::integrations::DatabaseAsk<'a>,
    ) -> features::integrations::Reading<'a, features::integrations::DatabaseAnswer> {
        Box::pin(self.databases.read(postgres, ask))
    }

    fn github<'a>(
        &'a self,
        repository: &'a features::integrations::Repository,
        ask: &'a features::integrations::GithubAsk,
    ) -> features::integrations::Reading<'a, features::integrations::GithubAnswer> {
        Box::pin(async move {
            let Some(client) = &self.github else {
                return Err(features::integrations::Unread::Failed(
                    "this garimpo has no GitHub App".to_owned(),
                ));
            };
            github::read(client, repository, ask).await
        })
    }

    fn page<'a>(
        &'a self,
        site: &'a integrations::config::Site,
        path: &'a str,
    ) -> features::integrations::Reading<'a, features::integrations::PageAnswer> {
        Box::pin(self.read_page(site, path))
    }

    fn audit<'a>(
        &'a self,
        site: &'a integrations::config::Site,
        audit: &'a integrations::config::Audit,
        path: &'a str,
        device: features::integrations::Device,
    ) -> features::integrations::Reading<'a, integrations::audit::Report> {
        Box::pin(self.read_audit(site, audit, path, device))
    }
}

fn failed(reason: impl Into<String>) -> features::integrations::Unread {
    features::integrations::Unread::Failed(reason.into())
}

fn refused(reason: impl Into<String>) -> features::integrations::Unread {
    features::integrations::Unread::Refused(reason.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_analyst_waits_for_the_slowest_read() {
        let margin = std::time::Duration::from_secs(30);
        let query = std::time::Duration::from_secs(u64::from(integrations::config::SECONDS_MAX));
        let database = super::postgres::TURN_WAIT_MAX + query + super::postgres::OVERHEAD_MAX;
        let slowest = database.max(super::site::AUDIT_TIMEOUT);
        assert!(slowest + margin <= garimpo_analyst::claude::TOOL_CALL_MAX);
    }
}
