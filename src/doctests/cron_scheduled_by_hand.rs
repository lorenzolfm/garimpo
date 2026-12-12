drop(ci_server::cron::Scheduled::<ci_server::cron::Schedule> {
    key: database::queries::cron_runs::Key::new("a-removed-cron"),
    _schedule: std::marker::PhantomData,
});
