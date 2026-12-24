pub mod agent;
pub mod browser;
pub mod claude;
pub mod credential;
pub mod harness;
pub mod options;
mod process;
pub mod proxy;
pub mod work_dir;

#[expect(
    clippy::pedantic,
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "it is generated from proto/garimpo/v1, so there is nothing here to change"
)]
pub mod proto {
    tonic::include_proto!("garimpo.v1");
}

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(20);
const LOOK_FOR_TOKEN_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug)]
pub enum Error {
    Runtime(std::io::Error),
    Signal(std::io::Error),
    Endpoint(tonic::transport::Error),
    Credential(crate::credential::Error),
    Refused(tonic::Status),
    WorkRoot(std::path::PathBuf, std::io::Error),
    Home,
    Browser(crate::browser::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runtime(error) => write!(formatter, "failed to start the runtime: {error}"),
            Self::Signal(error) => write!(formatter, "failed to listen for signals: {error}"),
            Self::Endpoint(error) => write!(formatter, "invalid --server: {error}"),
            Self::Credential(error) => std::fmt::Display::fmt(error, formatter),
            Self::Refused(status) => write!(
                formatter,
                "garimpo refused this analyst's credential ({}); if it was revoked, remove the \
                 credential from --state-dir and pair again",
                status.message()
            ),
            Self::WorkRoot(path, error) => {
                write!(formatter, "failed to use {} for work: {error}", path.display())
            },
            Self::Browser(error) => write!(formatter, "--browser-binary: {error}"),
            Self::Home => {
                formatter.write_str("HOME isn't set, and a harness finds its login through it")
            },
        }
    }
}

impl std::error::Error for Error {}

pub fn channel(server: &str) -> Result<tonic::transport::Channel, Error> {
    Ok(tonic::transport::Endpoint::from_shared(server.to_owned())
        .map_err(Error::Endpoint)?
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Some(KEEPALIVE))
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_while_idle(true)
        .connect_lazy())
}

pub fn run(options: crate::options::RunOptions) -> Result<(), Error> {
    let environment = crate::harness::Environment::of_this_process().ok_or(Error::Home)?;
    let runtime = tokio::runtime::Runtime::new().map_err(Error::Runtime)?;
    runtime.block_on(async move {
        let stop = stop_on_signals()?;
        let channel = channel(&options.server)?;
        let work_path = options.state_dir.join("work");
        let work_root = crate::work_dir::WorkRoot::open(work_path.clone())
            .map_err(|error| Error::WorkRoot(work_path, error))?;
        let work_root = std::sync::Arc::new(work_root);
        let browser = match options.browser_binary {
            None => None,
            Some(binary) => {
                let chrome = crate::browser::Chrome::new(
                    binary,
                    environment.clone(),
                    std::sync::Arc::clone(&work_root),
                );
                let chrome = match &options.axe_script {
                    None => chrome,
                    Some(script) => chrome.with_axe(script).map_err(Error::Browser)?,
                };
                let version = chrome.check().await.map_err(Error::Browser)?;
                tracing::info!(version, "design loops can run here");
                Some(chrome)
            },
        };
        let paired = crate::credential::load_or_pair(
            &options.state_dir,
            options.token_file.as_deref(),
            &channel,
            LOOK_FOR_TOKEN_EVERY,
            &stop,
        );
        let Some(bearer) = paired.await.map_err(Error::Credential)? else {
            return Ok(());
        };
        let harnesses: Vec<Box<dyn crate::harness::Harness>> =
            vec![Box::new(crate::claude::Claude::new(
                options.claude_binary,
                options.claude_model,
                environment,
                work_root,
            ))];
        let settings = crate::agent::Settings::new(options.mcp_url);
        let client = crate::agent::client(channel, bearer);
        let browser = browser.as_ref().map(|chrome| -> &dyn crate::browser::Browser { chrome });
        crate::agent::work(&client, &harnesses, browser, &settings, &stop).await
    })
}

fn stop_on_signals() -> Result<tokio_util::sync::CancellationToken, Error> {
    let listen = |kind| tokio::signal::unix::signal(kind).map_err(Error::Signal);
    let mut terminate = listen(tokio::signal::unix::SignalKind::terminate())?;
    let mut interrupt = listen(tokio::signal::unix::SignalKind::interrupt())?;
    let stop = tokio_util::sync::CancellationToken::new();
    let stopped = stop.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
        tracing::info!("stopping");
        stopped.cancel();
    });
    Ok(stop)
}
