const EXAMPLES: [(&str, &str, &str); 4] = [
    (
        "despesas",
        include_str!("../examples/integrations/despesas.toml"),
        include_str!("../examples/integrations/fixtures/despesas.toml"),
    ),
    (
        "hohoyou",
        include_str!("../examples/integrations/hohoyou.toml"),
        include_str!("../examples/integrations/fixtures/hohoyou.toml"),
    ),
    (
        "palheiro",
        include_str!("../examples/integrations/palheiro.toml"),
        include_str!("../examples/integrations/fixtures/palheiro.toml"),
    ),
    (
        "serialmint",
        include_str!("../examples/integrations/serialmint.toml"),
        include_str!("../examples/integrations/fixtures/serialmint.toml"),
    ),
];

#[cfg(test)]
mod tests {
    struct Directory(std::path::PathBuf);

    impl Drop for Directory {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    impl Directory {
        fn new(name: &str) -> Self {
            let process = std::process::id();
            let path = std::env::temp_dir().join(format!("garimpo-integrations-{name}-{process}"));
            std::fs::create_dir_all(path.join("fixtures")).unwrap();
            Self(path)
        }

        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.0.join(file), text).unwrap();
        }

        fn errors(&self) -> Vec<String> {
            let found = garimpo::integrations::load(&self.0).err().unwrap_or_default();
            let folder = format!("{}/", self.0.display());
            found.iter().map(|error| error.to_string().replace(&folder, "")).collect()
        }
    }

    async fn tested(
        config: &integrations::config::Config,
        fixtures: &integrations::fixture::Fixtures,
        scratch: &tokio_postgres::Config,
    ) -> Vec<(String, Result<(), String>)> {
        garimpo::integrations::fixtures::run(config, fixtures, Some(scratch))
            .await
            .into_iter()
            .map(|tested| (format!("{}: {}", tested.query, tested.when), tested.result))
            .collect()
    }

    #[tokio::test]
    async fn every_example_query_fires_and_stays_quiet_on_its_fixtures() {
        let directory = Directory::new("examples");
        for (project, config, fixtures) in crate::EXAMPLES {
            directory.write(&format!("{project}.toml"), config);
            directory.write(&format!("fixtures/{project}.toml"), fixtures);
        }
        let loaded = garimpo::integrations::load(&directory.0).unwrap();
        let projects: Vec<&str> = loaded.iter().map(|loaded| loaded.config.project()).collect();
        assert_eq!(projects, crate::EXAMPLES.map(|(project, ..)| project));

        let test_database = database::testing::test_database().await;
        let scratch: tokio_postgres::Config = test_database.url().parse().unwrap();
        for garimpo::integrations::Loaded { config, .. } in &loaded {
            let fixtures =
                garimpo::integrations::fixtures::load(&directory.0, config).unwrap().unwrap();
            let tested = tested(config, &fixtures, &scratch).await;
            assert_eq!(tested.len(), fixtures.cases().len());
            for (case, result) in tested {
                assert_eq!(result, Ok(()), "{}: {case}", config.project());
            }
            let without = garimpo::integrations::fixtures::run(config, &fixtures, None).await;
            assert!(without.len() < fixtures.cases().len());
        }
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        let left = "SELECT (SELECT count(*) FROM pg_roles WHERE rolname = 'garimpo_fixture')
        + (SELECT count(*) FROM pg_namespace WHERE nspname = 'loops')";
        assert_eq!(client.query_one(left, &[]).await.unwrap().get::<_, i64>(0), 0);
    }

    #[tokio::test]
    async fn a_wrong_query_or_expectation_fails_its_case() {
        let config = crate::EXAMPLES[3].1;
        let run = async |config: &str, fixtures: &str| {
            let config = integrations::config::parse(config).unwrap();
            let fixtures = integrations::fixture::parse(&config, fixtures).unwrap();
            let test_database = database::testing::test_database().await;
            let scratch = test_database.url().parse().unwrap();
            let mut tested = tested(&config, &fixtures, &scratch).await;
            tested.swap_remove(0).1.unwrap_err()
        };
        let fixtures = crate::EXAMPLES[3].2;
        let looser = config.replacen("threshold = 0", "threshold = 1", 1);
        assert_eq!(run(&looser, fixtures).await, "stayed quiet, and should fire");
        let hidden = config.replacen("count(*) AS stuck", "count(id) AS stuck", 1);
        let refused = run(&hidden, fixtures).await;
        assert!(refused.contains("permission denied for table melt_quotes"), "{refused}");
        let masked = config.replacen("count(*) AS stuck", "max(unit) AS stuck", 1);
        let refused = run(&masked, fixtures).await;
        assert_eq!(refused, "the query's value column is missing, masked or not a number");
        let broken = fixtures.replacen("'sat', now()", "'sat', nov()", 1);
        let refused = run(config, &broken).await;
        assert!(refused.starts_with("rows: function nov() does not exist"), "{refused}");
    }

    #[test]
    fn a_directory_loads_only_if_every_file_is_right() {
        let directory = Directory::new("load");
        assert_eq!(garimpo::integrations::load(&directory.0), Ok(Vec::new()));
        directory.write("README.md", "not a project");
        directory.write(".hidden.toml", "not = a project");
        directory.write("serialmint.toml", crate::EXAMPLES[3].1);
        assert_eq!(garimpo::integrations::load(&directory.0).unwrap().len(), 1);
        directory.write("other.toml", crate::EXAMPLES[3].1);
        directory
            .write("wrong.toml", "project = \"wrong\"\nreads = \"Nothing.\"\npassword = \"x\"");
        let errors = directory.errors();
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0], "other.toml: must be named serialmint.toml");
        assert!(errors[1].starts_with("wrong.toml: invalid TOML: unknown field `password`"));
        let missing = garimpo::integrations::load(&directory.0.join("missing"));
        assert_eq!(missing.unwrap_err().len(), 1);
    }
}
