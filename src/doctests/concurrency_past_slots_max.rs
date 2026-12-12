const PAST: ci_server::outbox::Concurrency =
    ci_server::outbox::Concurrency::concurrent(ci_server::outbox::SLOTS_MAX + 1);
