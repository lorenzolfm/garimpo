fn table_line(table: &crate::config::Table) -> String {
    let shown = if table.shown().is_empty() {
        "values only through aggregates".to_owned()
    } else {
        format!("values shown: {}", table.shown().join(", "))
    };
    format!("{}.{} ({}; {shown})", table.schema(), table.name(), table.columns().join(", "))
}

fn postgres_lines(postgres: &crate::config::Postgres) -> Vec<String> {
    let budget = postgres.budget();
    let mut lines = vec![format!(
        "Postgres: database {} as role {}, read-only. A query returns at most {} rows, runs for at \
         most {} s and may cost at most {} by the planner's estimate. {} queries a day.",
        postgres.database(),
        postgres.user(),
        budget.rows,
        budget.seconds,
        budget.cost,
        budget.reads_per_day,
    )];
    lines.extend(postgres.tables().iter().map(table_line));
    if !postgres.functions().is_empty() {
        lines.push(format!(
            "Functions that read with their owner's rights: {}",
            postgres.functions().join(", ")
        ));
    }
    lines
}

fn github_line(github: &crate::config::Github) -> String {
    let reads: Vec<&str> = github.reads().map(crate::config::GithubRead::label).collect();
    let files = if github.files().is_empty() {
        String::new()
    } else {
        format!(" Files: {}.", github.files().join(", "))
    };
    format!(
        "GitHub: {} of the project's repository.{files} {} reads a day.",
        reads.join(", "),
        github.reads_per_day(),
    )
}

fn site_lines(site: &crate::config::Site) -> Vec<String> {
    let pages = match site.pages() {
        crate::config::Pages::Every => "every public page".to_owned(),
        crate::config::Pages::Listed(paths) => format!("the public pages {}", paths.join(", ")),
    };
    let mut lines = vec![format!(
        "Website: {pages} of {}, without signing in. {} pages a day.",
        site.url(),
        site.reads_per_day(),
    )];
    lines.extend(site.audit().map(|audit| {
        format!(
            "Website audit: Google PageSpeed Insights runs Lighthouse and axe on the same pages \
             and takes a screenshot. {} audits a day.",
            audit.audits_per_day(),
        )
    }));
    lines
}

#[must_use]
pub fn lines(config: &crate::config::Config) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(config.postgres().map(postgres_lines).into_iter().flatten());
    lines.extend(config.github().map(github_line));
    lines.extend(config.site().map(site_lines).into_iter().flatten());
    lines
}
