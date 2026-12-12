#[derive(serde::Serialize, serde::Deserialize)]
struct Sample;

impl ci_server::outbox::Message for Sample {
    const ADDRESS: ci_server::outbox::Address = ci_server::outbox::Address::new("sample");
    const KIND: ci_server::outbox::Kind = ci_server::outbox::Kind::Lasting;
    const CONCURRENCY: ci_server::outbox::Concurrency =
        ci_server::outbox::Concurrency::concurrent(ci_server::outbox::SLOTS_MAX);
}

impl ci_server::outbox::Outside for Sample {
    const TRANSACTIONS: database::Budget = database::Budget::of(0);

    fn handle(
        _: ci_server::outbox::Context,
        _: ci_server::outbox::MessageId,
        _: Self,
    ) -> impl Future<Output = Result<(), ci_server::outbox::Error>> {
        std::future::ready(Ok(()))
    }
}

const _: ci_server::outbox::Handler = ci_server::outbox::Handler::outside::<Sample>();
