pub static HANDLERS: &[crate::outbox::Handler] =
    &[crate::outbox::Handler::outside::<features::github::ReportCheckRun>()];
