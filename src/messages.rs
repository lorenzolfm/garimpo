pub static HANDLERS: &[crate::outbox::Handler] = &[
    crate::outbox::Handler::outside::<features::github::ReportCheckRun>(),
    crate::outbox::Handler::prepared::<features::github::ResolvePullRequestComment>(),
    crate::outbox::Handler::prepared::<features::before_merge::Update>(),
    crate::outbox::Handler::prepared::<features::github::SyncProjectConfig>(),
    crate::outbox::Handler::outside::<features::sentinel::SentinelGithubWrite>(),
    crate::outbox::Handler::prepared::<features::sentinel::webhook::TriageNotification>(),
    crate::outbox::Handler::outside::<features::notifications::DeliverNotification>(),
    crate::outbox::Handler::outside::<features::notifications::DeliverWorkerGateAlert>(),
];

#[cfg(test)]
mod tests {
    #[test]
    fn handlers_fit_within_outbox_limits() {
        let outbox = crate::outbox::Outbox::new(crate::messages::HANDLERS).unwrap();
        assert_eq!(outbox.addresses().len(), crate::messages::HANDLERS.len());
    }
}
