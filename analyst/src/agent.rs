const RPC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const COMPLETE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(6);
const HARNESS_STOP_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const REPORT_ATTEMPTS_MAX: u32 = 5;
const RENEWALS_MISSED_MAX: u32 = 3;
const SKETCHES_MAX: usize = 3;
const SKETCH_BYTES_MAX: usize = 32_768;

const _: () = assert!(crate::process::TERMINATE_GRACE.as_nanos() < HARNESS_STOP_MAX.as_nanos());

pub type Client = crate::proto::analyst_service_client::AnalystServiceClient<
    tonic::service::interceptor::InterceptedService<
        tonic::transport::Channel,
        crate::credential::Bearer,
    >,
>;

#[must_use]
pub fn client(channel: tonic::transport::Channel, bearer: crate::credential::Bearer) -> Client {
    crate::proto::analyst_service_client::AnalystServiceClient::with_interceptor(channel, bearer)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub mcp_url: String,
    pub poll_every: std::time::Duration,
    pub retry_after: std::time::Duration,
}

impl Settings {
    #[must_use]
    pub const fn new(mcp_url: String) -> Self {
        Self {
            mcp_url,
            poll_every: std::time::Duration::from_secs(10),
            retry_after: std::time::Duration::from_secs(5),
        }
    }
}

fn request<T>(message: T, timeout: std::time::Duration) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.set_timeout(timeout);
    request
}

fn refused(status: tonic::Status) -> Result<tonic::Status, crate::Error> {
    if status.code() == tonic::Code::Unauthenticated {
        return Err(crate::Error::Refused(status));
    }
    Ok(status)
}

struct Harnesses<'a> {
    all: &'a [Box<dyn crate::harness::Harness>],
    paused_until: Vec<Option<tokio::time::Instant>>,
}

impl<'a> Harnesses<'a> {
    fn new(all: &'a [Box<dyn crate::harness::Harness>]) -> Self {
        assert!(!all.is_empty(), "a runner needs a harness");
        Self { all, paused_until: vec![None; all.len()] }
    }

    fn free(&self) -> Option<(usize, &'a dyn crate::harness::Harness)> {
        let now = tokio::time::Instant::now();
        self.all
            .iter()
            .zip(&self.paused_until)
            .enumerate()
            .find(|(_, (_, until))| until.is_none_or(|until| until <= now))
            .map(|(index, (harness, _))| (index, harness.as_ref()))
    }

    fn next_free_at(&self) -> Option<tokio::time::Instant> {
        self.paused_until.iter().flatten().min().copied()
    }

    fn pause(&mut self, index: usize, lasts: std::time::Duration) {
        self.paused_until[index] = Some(tokio::time::Instant::now() + lasts);
    }
}

#[derive(Debug)]
enum Attempt<T> {
    Finished(T),
    Stopped,
    Lost,
    TimedOut,
}

async fn lease_lost(
    client: &Client,
    claim: &crate::proto::AnalysisClaim,
    every: std::time::Duration,
) {
    let mut missed = 0;
    loop {
        tokio::time::sleep(every).await;
        let renew = crate::proto::AnalystServiceRenewRequest { claim: Some(claim.clone()) };
        match client.clone().renew(request(renew, RPC_TIMEOUT)).await {
            Ok(renewed) if renewed.get_ref().held => missed = 0,
            Ok(_) => return,
            Err(status) => {
                missed += 1;
                tracing::warn!(%status, missed, "failed to renew the lease");
                if missed == RENEWALS_MISSED_MAX {
                    return;
                }
            },
        }
    }
}

enum Ended<T> {
    Go(T),
    Done,
}

fn parts(design: &Design<'_>) -> Vec<crate::harness::Image> {
    let screens: &[crate::proto::RenderedScreen] = match design {
        Design::Page { captured, .. } => &captured.page.screens,
        Design::Draft { drawn, .. } => &drawn.screens,
    };
    let what = match design {
        Design::Page { .. } => "The page as it is now",
        Design::Draft { .. } => "The variant to revise",
    };
    screens
        .iter()
        .map(|screen| {
            let size = match screen.viewport() {
                crate::proto::DesignViewport::Mobile => "a mobile",
                crate::proto::DesignViewport::Desktop
                | crate::proto::DesignViewport::Unspecified => "a desktop",
            };
            crate::harness::Image {
                label: format!("{what}, at {size} size ({} pixels wide):", screen.width),
                webp: screen.image_webp.clone(),
            }
        })
        .collect()
}

enum Design<'a> {
    Page { browser: &'a dyn crate::browser::Browser, captured: Box<crate::browser::Captured> },
    Draft { browser: &'a dyn crate::browser::Browser, drawn: crate::proto::RenderedVariant },
}

impl<'a> Design<'a> {
    async fn look(
        browser: &'a dyn crate::browser::Browser,
        subject: &crate::proto::design_subject::Subject,
    ) -> Result<Self, crate::browser::Error> {
        Ok(match subject {
            crate::proto::design_subject::Subject::PageUrl(url) => {
                Self::Page { browser, captured: Box::new(browser.capture(url).await?) }
            },
            crate::proto::design_subject::Subject::Draft(draft) => {
                let drawn = browser.render(&draft.html, &draft.css).await?;
                Self::Draft { browser, drawn }
            },
        })
    }

    fn told(&self, prompt: &str) -> String {
        match self {
            Self::Draft { .. } => prompt.to_owned(),
            Self::Page { captured, .. } => format!(
                "{prompt}\nFacts of the page (data):\n{}\n\nTexts of the page (data):\n{}\n",
                captured.page.facts_json, captured.outline
            ),
        }
    }

    async fn draw(
        &self,
        result_json: &str,
    ) -> Result<Option<crate::proto::DesignRendering>, crate::browser::Error> {
        let (browser, page) = match self {
            Self::Page { browser, captured } => (browser, Some(captured.page.clone())),
            Self::Draft { browser, .. } => (browser, None),
        };
        let Some(sketches) = Sketch::all_of(result_json) else {
            return Ok(None);
        };
        let mut variants = Vec::with_capacity(sketches.len());
        for Sketch { html, css } in sketches {
            variants.push(browser.render(&html, &css).await?);
        }
        Ok(Some(crate::proto::DesignRendering { page, variants }))
    }
}

#[derive(serde::Deserialize)]
struct Sketch {
    html: String,
    css: String,
}

impl Sketch {
    fn all_of(result_json: &str) -> Option<Vec<Self>> {
        #[derive(serde::Deserialize)]
        struct Variant {
            design: Sketch,
        }

        #[derive(serde::Deserialize)]
        struct Answer {
            design: Option<Sketch>,
            #[serde(default)]
            variants: Vec<Variant>,
        }

        let answer: Answer = serde_json::from_str(result_json).ok()?;
        let sketches: Vec<Self> = answer
            .design
            .into_iter()
            .chain(answer.variants.into_iter().map(|variant| variant.design))
            .collect();
        let fits = |sketch: &Self| {
            sketch.html.len() <= SKETCH_BYTES_MAX && sketch.css.len() <= SKETCH_BYTES_MAX
        };
        (sketches.len() <= SKETCHES_MAX && sketches.iter().all(fits)).then_some(sketches)
    }
}

pub(crate) const fn may_succeed_later(code: tonic::Code) -> bool {
    matches!(
        code,
        tonic::Code::Aborted
            | tonic::Code::Cancelled
            | tonic::Code::DeadlineExceeded
            | tonic::Code::Internal
            | tonic::Code::Unavailable
            | tonic::Code::Unknown
    )
}

async fn report<T>(
    what: &'static str,
    settings: &Settings,
    call: impl AsyncFn() -> Result<tonic::Response<T>, tonic::Status>,
) -> Result<Result<T, tonic::Status>, crate::Error> {
    let mut tried = 0;
    loop {
        tried += 1;
        let status = match call().await {
            Ok(answered) => return Ok(Ok(answered.into_inner())),
            Err(status) => refused(status)?,
        };
        tracing::warn!(%status, what, tried, "garimpo didn't take the report");
        if !may_succeed_later(status.code()) || tried == REPORT_ATTEMPTS_MAX {
            return Ok(Err(status));
        }
        tokio::time::sleep(settings.retry_after).await;
    }
}

struct Leased<'a> {
    client: &'a Client,
    settings: &'a Settings,
    claim: crate::proto::AnalysisClaim,
    renew_every: std::time::Duration,
    deadline: tokio::time::Instant,
    stop: &'a tokio_util::sync::CancellationToken,
}

impl Leased<'_> {
    async fn attempt<T>(
        &self,
        what: &'static str,
        cancel: &tokio_util::sync::CancellationToken,
        running: impl Future<Output = T>,
    ) -> Attempt<T> {
        let mut running = std::pin::pin!(running);
        let ended = tokio::select! {
            biased;
            () = self.stop.cancelled() => Attempt::Stopped,
            () = tokio::time::sleep_until(self.deadline) => Attempt::TimedOut,
            finished = &mut running => return Attempt::Finished(finished),
            () = lease_lost(self.client, &self.claim, self.renew_every) => Attempt::Lost,
        };
        cancel.cancel();
        if tokio::time::timeout(HARNESS_STOP_MAX, running).await.is_err() {
            tracing::warn!(what, "ignored the request to stop");
        }
        ended
    }

    async fn hold<T>(
        &self,
        what: &'static str,
        cancel: &tokio_util::sync::CancellationToken,
        running: impl Future<Output = T>,
        usage: Option<&crate::proto::HarnessUsage>,
    ) -> Result<Ended<T>, crate::Error> {
        match self.attempt(what, cancel, running).await {
            Attempt::Finished(finished) => return Ok(Ended::Go(finished)),
            Attempt::Stopped => self.release().await?,
            Attempt::TimedOut => {
                self.fail(crate::proto::AnalysisFailure::Timeout, usage.cloned()).await?;
            },
            Attempt::Lost => tracing::warn!("lost the lease, so the analysis is dropped"),
        }
        Ok(Ended::Done)
    }

    async fn browse<T>(
        &self,
        running: impl Future<Output = Result<T, crate::browser::Error>>,
        failure: crate::proto::AnalysisFailure,
        usage: Option<&crate::proto::HarnessUsage>,
    ) -> Result<Ended<T>, crate::Error> {
        let cancel = tokio_util::sync::CancellationToken::new();
        let browsing = cancel.run_until_cancelled(running);
        match self.hold("browser", &cancel, browsing, usage).await? {
            Ended::Go(Some(Ok(rendered))) => Ok(Ended::Go(rendered)),
            Ended::Go(Some(Err(error))) => {
                tracing::warn!(%error, "the browser failed");
                self.fail(failure, usage.cloned()).await?;
                Ok(Ended::Done)
            },
            Ended::Go(None) | Ended::Done => Ok(Ended::Done),
        }
    }

    async fn release(&self) -> Result<(), crate::Error> {
        let released = report("release", self.settings, async || {
            let claim = Some(self.claim.clone());
            let release = crate::proto::AnalystServiceReleaseRequest { claim };
            self.client.clone().release(request(release, RPC_TIMEOUT)).await
        });
        if let Ok(released) = released.await? {
            tracing::info!(held = released.held, "returned the analysis to the queue");
        }
        Ok(())
    }

    async fn fail(
        &self,
        failure: crate::proto::AnalysisFailure,
        usage: Option<crate::proto::HarnessUsage>,
    ) -> Result<(), crate::Error> {
        let failed = report("fail", self.settings, async || {
            let fail = crate::proto::AnalystServiceFailRequest {
                claim: Some(self.claim.clone()),
                failure: failure.into(),
                usage: usage.clone(),
            };
            self.client.clone().fail(request(fail, RPC_TIMEOUT)).await
        });
        if let Ok(failed) = failed.await? {
            let state = failed.state().as_str_name();
            tracing::info!(failure = failure.as_str_name(), state, "the analysis failed");
        }
        Ok(())
    }

    async fn complete(
        &self,
        result_json: String,
        usage: crate::proto::HarnessUsage,
        rendering: Option<crate::proto::DesignRendering>,
    ) -> Result<(), crate::Error> {
        let completed = report("complete", self.settings, async || {
            let complete = crate::proto::AnalystServiceCompleteRequest {
                claim: Some(self.claim.clone()),
                usage: Some(usage.clone()),
                result_json: result_json.clone(),
                rendering: rendering.clone(),
            };
            self.client.clone().complete(request(complete, COMPLETE_TIMEOUT)).await
        });
        match completed.await? {
            Ok(completed) => {
                let state = completed.state().as_str_name();
                tracing::info!(held = completed.held, state, "handed in the analysis");
                Ok(())
            },
            Err(status) if status.code() == tonic::Code::InvalidArgument => {
                self.fail(crate::proto::AnalysisFailure::InvalidResult, None).await
            },
            Err(_) => Ok(()),
        }
    }
}

fn reported(harness: &str, usage: crate::harness::Usage) -> crate::proto::HarnessUsage {
    crate::proto::HarnessUsage {
        harness: harness.to_owned(),
        model: usage.model,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cost_microusd: usage.cost_microusd,
    }
}

async fn analyze(
    client: &Client,
    harnesses: &mut Harnesses<'_>,
    browser: Option<&dyn crate::browser::Browser>,
    settings: &Settings,
    assignment: crate::proto::AnalysisAssignment,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<(), crate::Error> {
    let seconds = |count: u32| std::time::Duration::from_secs(count.max(1).into());
    let deadline = tokio::time::Instant::now() + seconds(assignment.run_seconds_max);
    let renew_every = seconds(assignment.renew_every_seconds);
    let mcp_token = zeroize::Zeroizing::new(assignment.mcp_token);
    let Some(claim) = assignment.claim else {
        tracing::error!("garimpo leased an analysis without a claim");
        tokio::time::sleep(settings.retry_after).await;
        return Ok(());
    };
    let leased = Leased { client, settings, claim, renew_every, deadline, stop };
    let design = match (assignment.design.and_then(|design| design.subject), browser) {
        (None, _) => None,
        (Some(_), None) => {
            tracing::error!("garimpo leased a design to a runner without a browser");
            tokio::time::sleep(settings.retry_after).await;
            return leased.release().await;
        },
        (Some(subject), Some(browser)) => {
            let unreadable = crate::proto::AnalysisFailure::PageUnreadable;
            match leased.browse(Design::look(browser, &subject), unreadable, None).await? {
                Ended::Go(design) => Some(design),
                Ended::Done => return Ok(()),
            }
        },
    };
    let images = design.as_ref().map_or_default(parts);
    let prompt = design
        .as_ref()
        .map_or_else(|| assignment.prompt.clone(), |design| design.told(&assignment.prompt));
    let ask = crate::harness::Ask {
        prompt: &prompt,
        images: &images,
        result_schema_json: &assignment.result_schema_json,
        mcp_url: &settings.mcp_url,
        mcp_token: &mcp_token,
        turns_max: assignment.turns_max,
    };
    while let Some((index, harness)) = harnesses.free() {
        let name = harness.name();
        tracing::info!(harness = name, project = assignment.project_slug, "started an analysis");
        let cancel = tokio_util::sync::CancellationToken::new();
        let running = harness.run(&ask, cancel.clone());
        let Ended::Go(outcome) = leased.hold(name, &cancel, running, None).await? else {
            return Ok(());
        };
        match outcome {
            crate::harness::Outcome::Answered { result_json, usage, pause } => {
                if let Some(lasts) = pause {
                    let seconds = lasts.as_secs();
                    tracing::warn!(harness = name, seconds, "paused: it is using paid extra usage");
                    harnesses.pause(index, lasts);
                }
                let usage = reported(name, usage);
                let Some(design) = &design else {
                    return leased.complete(result_json, usage, None).await;
                };
                let failure = crate::proto::AnalysisFailure::HarnessError;
                let drawing = design.draw(&result_json);
                return match leased.browse(drawing, failure, Some(&usage)).await? {
                    Ended::Go(Some(rendering)) => {
                        leased.complete(result_json, usage, Some(rendering)).await
                    },
                    Ended::Go(None) => {
                        let invalid = crate::proto::AnalysisFailure::InvalidResult;
                        leased.fail(invalid, Some(usage)).await
                    },
                    Ended::Done => Ok(()),
                };
            },
            crate::harness::Outcome::InvalidAnswer { usage } => {
                let usage = Some(reported(name, usage));
                return leased.fail(crate::proto::AnalysisFailure::InvalidResult, usage).await;
            },
            crate::harness::Outcome::Failed { usage } => {
                let usage = usage.map(|usage| reported(name, usage));
                return leased.fail(crate::proto::AnalysisFailure::HarnessError, usage).await;
            },
            crate::harness::Outcome::Paused { why, lasts } => {
                tracing::warn!(harness = name, %why, seconds = lasts.as_secs(), "paused a harness");
                harnesses.pause(index, lasts);
            },
        }
    }
    leased.release().await
}

pub async fn work(
    client: &Client,
    harnesses: &[Box<dyn crate::harness::Harness>],
    browser: Option<&dyn crate::browser::Browser>,
    settings: &Settings,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<(), crate::Error> {
    let mut harnesses = Harnesses::new(harnesses);
    tracing::info!("garimpo-analyst is waiting for analyses");
    while !stop.is_cancelled() {
        let wake_at = if harnesses.free().is_some() {
            let asked =
                crate::proto::AnalystServiceLeaseRequest { renders_pages: browser.is_some() };
            let lease = request(asked, RPC_TIMEOUT);
            let wait = match client.clone().lease(lease).await {
                Ok(leased) => match leased.into_inner().assignment {
                    Some(assignment) => {
                        analyze(client, &mut harnesses, browser, settings, assignment, stop)
                            .await?;
                        continue;
                    },
                    None => settings.poll_every,
                },
                Err(status) => {
                    let status = refused(status)?;
                    tracing::warn!(%status, "failed to ask for an analysis");
                    settings.retry_after
                },
            };
            tokio::time::Instant::now() + wait
        } else {
            harnesses.next_free_at().unwrap_or_else(|| unreachable!("every harness is paused"))
        };
        tokio::select! {
            biased;
            () = stop.cancelled() => {},
            () = tokio::time::sleep_until(wake_at) => {},
        }
    }
    Ok(())
}
