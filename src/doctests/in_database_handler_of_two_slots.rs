#[derive(serde::Serialize, serde::Deserialize)]
struct Sample;

impl ci_server::outbox::Message for Sample {
    const ADDRESS: ci_server::outbox::Address = ci_server::outbox::Address::new("sample");
    const KIND: ci_server::outbox::Kind = ci_server::outbox::Kind::Lasting;
    const CONCURRENCY: ci_server::outbox::Concurrency =
        ci_server::outbox::Concurrency::concurrent(2);
}

impl ci_server::outbox::InDatabase for Sample {
    fn handle(
        _: &mut database::WriteConnection<'_>,
        _: ci_server::outbox::MessageId,
        _: &Self,
    ) -> impl Future<Output = Result<(), database::Error>> {
        std::future::ready(Ok(()))
    }
}

const _: ci_server::outbox::Handler = ci_server::outbox::Handler::in_database::<Sample>();
