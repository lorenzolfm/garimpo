use sha2::Digest as _;
use std::fmt::Write as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub(crate) const LOCK_FILE: &str = "flake.lock";
const LOCK_BYTES_MAX: u64 = 4 * 1024 * 1024;
const INPUTS_MAX: usize = 512;
const FILE_BYTES_MAX: u64 = 1024 * 1024 * 1024;
const NAR_BYTES_MAX: u64 = 8 * 1024 * 1024 * 1024;
const STORE_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(2);
const STORE_OUTPUT_BYTES_MAX: usize = 1024 * 1024;
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(4);
const DOWNLOAD_TRIES_MAX: u32 = 4;
const DOWNLOAD_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);
const SHARE_ARCHIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
const ARCHIVE_TRY_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
pub(crate) const STAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
const STORE_HASH_BYTES: usize = 20;
const DOWNLOAD_CONCURRENCY: std::num::NonZeroUsize = std::num::NonZeroUsize::new(8).unwrap();
const KEEP_CONCURRENCY: std::num::NonZeroUsize = std::num::NonZeroUsize::new(4).unwrap();

const _: () = assert!(INPUTS_MAX <= crate::cache_push::CACHE_PUSH_ROOT_PATHS_MAX);
const _: () = assert!(FILE_BYTES_MAX <= NAR_BYTES_MAX);
const _: () = assert!(DOWNLOAD_TRIES_MAX >= 2);
const _: () = assert!(STORE_COMMAND_TIMEOUT.as_secs() <= STAGE_TIMEOUT.as_secs());
const _: () = assert!(DOWNLOAD_TIMEOUT.as_secs() <= STAGE_TIMEOUT.as_secs());
const _: () =
    assert!(ARCHIVE_TRY_TIMEOUT.as_secs() <= crate::network_fetch::RETRY_WINDOW.as_secs());

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LockedInput {
    pub(crate) store_path: String,
    nar_sha256: [u8; 32],
}

#[derive(serde::Deserialize)]
struct RawLock {
    nodes: std::collections::BTreeMap<String, RawNode>,
}

#[derive(serde::Deserialize)]
struct RawNode {
    locked: Option<RawLocked>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLocked {
    nar_hash: Option<String>,
}

fn source_store_path(nar_sha256: &[u8; 32]) -> String {
    let mut inner = "source:sha256:".to_owned();
    for byte in nar_sha256 {
        write!(inner, "{byte:02x}")
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
    }
    inner.push_str(":/nix/store:source");
    let digest = sha2::Sha256::digest(inner.as_bytes());
    let mut folded = [0_u8; STORE_HASH_BYTES];
    for (index, byte) in digest.iter().enumerate() {
        folded[index % STORE_HASH_BYTES] ^= byte;
    }
    let path = format!("/nix/store/{}-source", nix_cache_core::encode_nixbase32(&folded));
    assert!(crate::cache_push::is_valid_store_path(&path));
    path
}

fn parse_lock(bytes: &[u8]) -> Result<Vec<LockedInput>, String> {
    let lock: RawLock =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid {LOCK_FILE}: {error}"))?;
    let mut inputs = std::collections::BTreeSet::new();
    for (name, node) in lock.nodes {
        let Some(nar_hash) = node.locked.and_then(|locked| locked.nar_hash) else {
            continue;
        };
        let nar_sha256 = crate::cache_push::parse_nix_sha256(&nar_hash)
            .map_err(|error| format!("invalid narHash of `{name}` in {LOCK_FILE}: {error}"))?;
        inputs.insert(LockedInput { store_path: source_store_path(&nar_sha256), nar_sha256 });
        if inputs.len() > INPUTS_MAX {
            return Err(format!("{LOCK_FILE} locks more than {INPUTS_MAX} inputs"));
        }
    }
    Ok(inputs.into_iter().collect())
}

pub(crate) async fn read_lock(source: &std::path::Path) -> Result<Vec<LockedInput>, String> {
    let path = source.join(LOCK_FILE);
    match tokio::fs::symlink_metadata(&path).await {
        Ok(metadata) if metadata.is_file() => {},
        Ok(_) => return Err(format!("{LOCK_FILE} is not a regular file")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("reading {LOCK_FILE}: {error}")),
    }
    let mut bytes = Vec::new();
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|error| format!("reading {LOCK_FILE}: {error}"))?;
    file.take(LOCK_BYTES_MAX + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| format!("reading {LOCK_FILE}: {error}"))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > LOCK_BYTES_MAX {
        return Err(format!("{LOCK_FILE} is larger than {LOCK_BYTES_MAX} bytes"));
    }
    parse_lock(&bytes)
}

fn archive_args() -> [&'static str; 5] {
    [
        "--extra-experimental-features",
        "nix-command flakes",
        "flake",
        "archive",
        "--no-update-lock-file",
    ]
}

async fn missing(
    nix_binary: &str,
    source: &std::path::Path,
    env: &[(String, String)],
    inputs: &[LockedInput],
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<LockedInput>, String> {
    let paths: Vec<String> = inputs.iter().map(|input| input.store_path.clone()).collect();
    let available = crate::cache_push::query_available(
        nix_binary,
        source,
        env,
        None,
        &paths,
        STORE_COMMAND_TIMEOUT,
        shutdown,
    )
    .await?;
    let available: std::collections::BTreeSet<String> = available.into_iter().collect();
    Ok(inputs.iter().filter(|input| !available.contains(&input.store_path)).cloned().collect())
}

pub(crate) struct Shared {
    pub(crate) source: std::path::PathBuf,
    pub(crate) env: Vec<(String, String)>,
}

pub(crate) async fn find_shared(
    nix_binary: &str,
    shared: &Shared,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<crate::cache_push::Built, String> {
    let Shared { source, env } = shared;
    let inputs = read_lock(source).await?;
    let mut absent = missing(nix_binary, source, env, &inputs, shutdown).await?;
    if !absent.is_empty() {
        let args = archive_args().map(str::to_owned);
        let (status, _, stderr) = crate::cache_push::run_nix_capture(
            nix_binary,
            &args,
            source,
            env,
            STORE_OUTPUT_BYTES_MAX,
            SHARE_ARCHIVE_TIMEOUT,
            shutdown,
        )
        .await?;
        if !status.success() {
            tracing::warn!(%status, stderr, "nix flake archive could not copy every flake input");
        }
        absent = missing(nix_binary, source, env, &inputs, shutdown).await?;
    }
    let roots: Vec<String> = inputs
        .iter()
        .filter(|input| !absent.contains(input))
        .map(|input| input.store_path.clone())
        .collect();
    let invocation = crate::cache_push::extract_nix_invocation(&[nix_binary.to_owned()]);
    let closure = crate::cache_push::query_closure_info(
        &invocation,
        source,
        env,
        &roots,
        STORE_COMMAND_TIMEOUT,
        shutdown,
    )
    .await?;
    let absent = absent.into_iter().map(|input| input.store_path).collect();
    let outputs = crate::cache_push::Outputs { invocation, roots, absent };
    Ok(crate::cache_push::Built { outputs, closure })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) in_store: usize,
    pub(crate) from_garimpo: usize,
    pub(crate) from_binary_cache: usize,
    pub(crate) from_source: usize,
    pub(crate) missing: usize,
}

impl Counts {
    const fn total(self) -> usize {
        self.in_store + self.from_garimpo + self.from_binary_cache + self.from_source + self.missing
    }

    fn line(self) -> String {
        format!(
            "flake inputs: {} locked, {} already in the store, {} from garimpo, {} from a public \
             binary cache, {} from their source, {} not fetched",
            self.total(),
            self.in_store,
            self.from_garimpo,
            self.from_binary_cache,
            self.from_source,
            self.missing
        )
    }
}

#[derive(Debug, Clone, Copy)]
enum Origin<'a> {
    Store,
    Garimpo(&'a std::path::Path),
    BinaryCaches,
}

pub(crate) trait NarSource {
    fn fetch(
        &self,
        store_path: &str,
        target: &std::path::Path,
    ) -> impl std::future::Future<Output = Result<u64, tonic::Status>> + Send;
}

pub(crate) struct GarimpoNars<'a> {
    pub(crate) client: &'a crate::agent::Client,
    pub(crate) job_id: i64,
    pub(crate) lease_id: i64,
}

impl GarimpoNars<'_> {
    async fn download(
        &self,
        store_path: &str,
        target: &std::path::Path,
    ) -> Result<u64, tonic::Status> {
        let mut request = tonic::Request::new(crate::proto::GetFlakeInputRequest {
            job_id: self.job_id,
            lease_id: self.lease_id,
            store_path: store_path.to_owned(),
        });
        request.set_timeout(DOWNLOAD_TIMEOUT);
        let mut stream = self.client.clone().get_flake_input(request).await?.into_inner();
        let first = stream.message().await?.and_then(|frame| frame.payload);
        let Some(crate::proto::get_flake_input_response::Payload::Nar(nar)) = first else {
            return Err(tonic::Status::data_loss("the stream must start with the NAR's sizes"));
        };
        if nar.nar_size == 0 || nar.nar_size > NAR_BYTES_MAX || nar.file_size > FILE_BYTES_MAX {
            return Err(tonic::Status::out_of_range("the flake input is too large"));
        }
        let mut file = tokio::fs::File::create(target).await?;
        let mut left = nar.file_size;
        while let Some(frame) = stream.message().await? {
            let Some(crate::proto::get_flake_input_response::Payload::Chunk(chunk)) = frame.payload
            else {
                return Err(tonic::Status::data_loss("expected a NAR chunk"));
            };
            left = u64::try_from(chunk.len())
                .ok()
                .filter(|&len| len > 0)
                .and_then(|len| left.checked_sub(len))
                .ok_or_else(|| tonic::Status::data_loss("the chunks do not fit the NAR"))?;
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        if left != 0 {
            return Err(tonic::Status::data_loss("the NAR was truncated"));
        }
        Ok(nar.nar_size)
    }
}

const fn may_pass(code: tonic::Code) -> bool {
    matches!(
        code,
        tonic::Code::Unavailable
            | tonic::Code::DeadlineExceeded
            | tonic::Code::Aborted
            | tonic::Code::Cancelled
            | tonic::Code::Unknown
            | tonic::Code::Internal
            | tonic::Code::ResourceExhausted
            | tonic::Code::DataLoss
    )
}

const fn concerns_one_input(code: tonic::Code) -> bool {
    matches!(code, tonic::Code::OutOfRange | tonic::Code::Internal | tonic::Code::DataLoss)
}

impl NarSource for GarimpoNars<'_> {
    async fn fetch(
        &self,
        store_path: &str,
        target: &std::path::Path,
    ) -> Result<u64, tonic::Status> {
        let mut attempt = 1;
        loop {
            match tokio::time::timeout(DOWNLOAD_TIMEOUT, self.download(store_path, target))
                .await
                .unwrap_or_else(|_| Err(tonic::Status::deadline_exceeded("the download stalled")))
            {
                Err(status) if may_pass(status.code()) && attempt < DOWNLOAD_TRIES_MAX => {
                    tracing::warn!(attempt, %status, "downloading a flake input failed; retrying");
                    tokio::time::sleep(DOWNLOAD_BACKOFF.saturating_mul(attempt)).await;
                    attempt += 1;
                },
                result => return result,
            }
        }
    }
}

pub(crate) struct Prefetch<'a, S> {
    pub(crate) nars: S,
    pub(crate) nix_binary: &'a str,
    pub(crate) source: &'a std::path::Path,
    pub(crate) scratch: &'a std::path::Path,
    pub(crate) env: &'a [(String, String)],
    pub(crate) stage_timeout: std::time::Duration,
    pub(crate) shutdown: &'a tokio_util::sync::CancellationToken,
}

impl<S: NarSource> Prefetch<'_, S> {
    pub(crate) async fn run(
        &self,
        inputs: &[LockedInput],
        logs: &crate::upload::Sender,
        stopper: &mut crate::process::Stopper,
    ) -> Result<Counts, crate::process::StopCause> {
        assert_ne!(inputs, []);
        let (mut counts, mut absent) = tokio::select! {
            biased;
            cause = stopper.wait() => return Err(cause),
            taken = self.take_without_source(inputs, logs) => taken,
        };
        if !absent.is_empty() {
            logs.system(&format!(
                "fetching {} flake input(s) from their source, because garimpo and the public \
                 binary caches could not give them",
                absent.len()
            ))
            .await;
            self.archive(logs, stopper).await?;
            let wanted = absent.len();
            absent = tokio::select! {
                biased;
                cause = stopper.wait() => return Err(cause),
                left = self.keep(&absent, Origin::Store) => left,
            };
            counts.from_source = wanted - absent.len();
        }
        counts.missing = absent.len();
        assert_eq!(counts.total(), inputs.len());
        logs.system(&counts.line()).await;
        tracing::info!(
            locked = inputs.len(),
            in_store = counts.in_store,
            from_garimpo = counts.from_garimpo,
            from_binary_cache = counts.from_binary_cache,
            from_source = counts.from_source,
            missing = counts.missing,
            "got a deploy's flake inputs"
        );
        Ok(counts)
    }

    async fn take_without_source(
        &self,
        inputs: &[LockedInput],
        logs: &crate::upload::Sender,
    ) -> (Counts, Vec<LockedInput>) {
        let mut counts = Counts::default();
        let absent =
            match missing(self.nix_binary, self.source, self.env, inputs, self.shutdown).await {
                Ok(absent) => absent,
                Err(error) => {
                    logs.system(&format!("could not look for flake inputs: {error}")).await;
                    return (counts, inputs.to_vec());
                },
            };
        let present: Vec<LockedInput> =
            inputs.iter().filter(|input| !absent.contains(input)).cloned().collect();
        let lost = self.keep(&present, Origin::Store).await;
        counts.in_store = present.len() - lost.len();
        let mut left = match self.download(&absent, logs).await {
            Ok(cache) => self.keep(&absent, Origin::Garimpo(&cache)).await,
            Err(error) => {
                logs.system(&format!("could not store flake inputs: {error}")).await;
                absent.clone()
            },
        };
        counts.from_garimpo = absent.len() - left.len();
        left.extend(lost);
        let absent = self.keep(&left, Origin::BinaryCaches).await;
        counts.from_binary_cache = left.len() - absent.len();
        (counts, absent)
    }

    async fn download(
        &self,
        absent: &[LockedInput],
        logs: &crate::upload::Sender,
    ) -> std::io::Result<std::path::PathBuf> {
        let cache = self.scratch.join("flake-inputs");
        tokio::fs::create_dir_all(cache.join("nar")).await?;
        tokio::fs::write(cache.join("nix-cache-info"), "StoreDir: /nix/store\n").await?;
        let deadline = tokio::time::Instant::now() + self.stage_timeout;
        let mut pool = BoundedPool::new(absent, DOWNLOAD_CONCURRENCY, async |input| {
            let target = cache.join(nar_file(input));
            (input, self.nars.fetch(&input.store_path, &target).await)
        });
        let gave_up = loop {
            let Ok(next) = tokio::time::timeout_at(deadline, pool.next()).await else {
                let limit = crate::job::backoff_text(self.stage_timeout);
                break Some(format!("garimpo did not send every flake input within {limit}"));
            };
            let Some((input, fetched)) = next else { break None };
            match fetched {
                Ok(nar_size) => {
                    let info = narinfo(input, &nar_file(input), nar_size);
                    tokio::fs::write(cache.join(narinfo_file(input)), info).await?;
                },
                Err(status) if status.code() == tonic::Code::NotFound => {},
                Err(status) => {
                    let line = format!(
                        "garimpo could not send flake input {}: {} ({:?})",
                        input.store_path,
                        status.message(),
                        status.code()
                    );
                    if !concerns_one_input(status.code()) {
                        break Some(line);
                    }
                    logs.system(&line).await;
                },
            }
        };
        drop(pool);
        if let Some(line) = gave_up {
            logs.system(&line).await;
        }
        Ok(cache)
    }

    async fn keep(&self, inputs: &[LockedInput], origin: Origin<'_>) -> Vec<LockedInput> {
        let program = std::path::Path::new(self.nix_binary).with_file_name("nix-store");
        let program = program.to_string_lossy().into_owned();
        let roots = self.scratch.join("flake-input-roots");
        if let Err(error) = tokio::fs::create_dir_all(&roots).await {
            tracing::warn!(%error, "could not create the directory for flake input roots");
            return inputs.to_vec();
        }
        let substituters = match origin {
            Origin::Store => Some(String::new()),
            Origin::Garimpo(cache) => Some(format!("file://{}", cache.display())),
            Origin::BinaryCaches => None,
        };
        let mut options = Vec::new();
        if let Some(substituters) = &substituters {
            for (name, value) in [
                ("substituters", substituters.as_str()),
                ("require-sigs", "true"),
                ("trusted-public-keys", ""),
            ] {
                options.extend(["--option", name, value].map(str::to_owned));
            }
        }
        let deadline = tokio::time::Instant::now() + self.stage_timeout;
        let obtainable = inputs.iter().filter(|input| match origin {
            Origin::Garimpo(cache) => cache.join(narinfo_file(input)).is_file(),
            Origin::Store | Origin::BinaryCaches => true,
        });
        let mut pool = BoundedPool::new(obtainable, KEEP_CONCURRENCY, async |input| {
            let time_left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if time_left.is_zero() {
                return None;
            }
            let path = &input.store_path;
            let mut args = options.clone();
            args.extend([
                "--add-root".to_owned(),
                roots.join(store_hash(path)).to_string_lossy().into_owned(),
                "--realise".to_owned(),
                path.clone(),
            ]);
            let ran = crate::cache_push::run_nix_capture(
                &program,
                &args,
                self.source,
                self.env,
                STORE_OUTPUT_BYTES_MAX,
                STORE_COMMAND_TIMEOUT.min(time_left),
                self.shutdown,
            )
            .await;
            match ran {
                Ok((status, ..)) if status.success() => Some(input),
                Ok((status, _, stderr)) => {
                    tracing::debug!(path, ?origin, %status, stderr, "Nix got no flake input");
                    None
                },
                Err(error) => {
                    tracing::warn!(path, %error, "could not keep a flake input");
                    None
                },
            }
        });
        let mut kept = std::collections::BTreeSet::new();
        while let Some(realised) = pool.next().await {
            kept.extend(realised);
        }
        inputs.iter().filter(|input| !kept.contains(input)).cloned().collect()
    }

    async fn archive(
        &self,
        logs: &crate::upload::Sender,
        stopper: &mut crate::process::Stopper,
    ) -> Result<(), crate::process::StopCause> {
        let argv: Vec<String> =
            std::iter::once(self.nix_binary).chain(archive_args()).map(str::to_owned).collect();
        let masker = logs.masker();
        let step = crate::process::Step {
            argv: &argv,
            cwd: self.source,
            env: self.env,
            stdout: crate::upload::Stream::System,
            stderr: crate::upload::Stream::System,
            masker: &masker,
        };
        let mut retries = crate::network_fetch::Retries::start("`nix flake archive`".to_owned());
        loop {
            let limit = ARCHIVE_TRY_TIMEOUT.min(retries.time_left());
            if limit.is_zero() {
                return Ok(());
            }
            let failure = match crate::process::run_with_timeout(&step, logs, stopper, limit).await
            {
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Stopped(cause)) => {
                    return Err(cause);
                },
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Exited {
                    status,
                    ..
                }) if status.success() => return Ok(()),
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Exited {
                    fetch_failure: Some(failure),
                    ..
                }) => failure,
                crate::process::TimedStepEnd::AttemptTimedOut { .. } => {
                    crate::network_fetch::FetchFailure {
                        kind: crate::network_fetch::FetchKind::NixDownload,
                        reason: format!("timed out after {}", crate::job::backoff_text(limit)),
                    }
                },
                crate::process::TimedStepEnd::Step(end) => {
                    tracing::warn!(?end, "nix flake archive failed");
                    logs.system("could not fetch every flake input; the step tries it itself")
                        .await;
                    return Ok(());
                },
            };
            match retries.after(&failure, logs, stopper).await? {
                crate::network_fetch::Next::TryAgain => {},
                crate::network_fetch::Next::GiveUp => return Ok(()),
            }
        }
    }
}

struct BoundedPool<I, F, Make> {
    items: I,
    make: Make,
    in_flight: Vec<std::pin::Pin<Box<F>>>,
    in_flight_max: std::num::NonZeroUsize,
}

impl<I, F, Make> BoundedPool<I, F, Make>
where
    I: Iterator,
    F: std::future::Future,
    Make: FnMut(I::Item) -> F,
{
    fn new(
        items: impl IntoIterator<IntoIter = I>,
        in_flight_max: std::num::NonZeroUsize,
        make: Make,
    ) -> Self {
        let in_flight = Vec::with_capacity(in_flight_max.get());
        Self { items: items.into_iter(), make, in_flight, in_flight_max }
    }

    async fn next(&mut self) -> Option<F::Output> {
        while self.in_flight.len() < self.in_flight_max.get()
            && let Some(item) = self.items.next()
        {
            self.in_flight.push(Box::pin((self.make)(item)));
        }
        if self.in_flight.is_empty() {
            return None;
        }
        std::future::poll_fn(|cx| {
            for index in 0..self.in_flight.len() {
                if let std::task::Poll::Ready(output) = self.in_flight[index].as_mut().poll(cx) {
                    drop(self.in_flight.swap_remove(index));
                    return std::task::Poll::Ready(Some(output));
                }
            }
            std::task::Poll::Pending
        })
        .await
    }
}

fn store_hash(store_path: &str) -> &str {
    let name = store_path.strip_prefix("/nix/store/").unwrap_or(store_path);
    name.split_once('-').map_or(name, |(hash, _)| hash)
}

fn nar_file(input: &LockedInput) -> String {
    format!("nar/{}.nar.zst", store_hash(&input.store_path))
}

fn narinfo_file(input: &LockedInput) -> String {
    format!("{}.narinfo", store_hash(&input.store_path))
}

fn narinfo(input: &LockedInput, file: &str, nar_size: u64) -> String {
    let hash = nix_cache_core::encode_nixbase32_sha256(&input.nar_sha256);
    format!(
        "StorePath: {}\nURL: {file}\nCompression: zstd\nNarHash: sha256:{hash}\n\
         NarSize: {nar_size}\nReferences: \nCA: fixed:r:sha256:{hash}\n",
        input.store_path
    )
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    const CRANE: &str = "/nix/store/sibcdzlyn8d707k1gi9wbliv585856yp-source";
    const SYSTEMS: &str = "/nix/store/3wgddllhk35g2vr8ybjczx2lkqnrsjw5-source";
    const LOCK: &str = r#"{
        "nodes": {
            "crane": { "locked": {
                "narHash": "sha256-nyuiKlVSUR0uSPxoChkjRiOyr9zib9OAqIDFeCLYntU=",
                "type": "github"
            } },
            "local": { "locked": { "path": "./dep", "type": "path" } },
            "systems": { "locked": {
                "narHash": "sha256-uuanbkFk8a313Zfrxdcz8Us/yQtaxNnKJtX8v0ZPpd8=",
                "type": "github"
            } },
            "systems_2": { "locked": {
                "narHash": "sha256-uuanbkFk8a313Zfrxdcz8Us/yQtaxNnKJtX8v0ZPpd8=",
                "type": "github"
            } },
            "root": { "inputs": { "crane": "crane" } }
        },
        "root": "root",
        "version": 7
    }"#;
    const NIX_STORE: &str = r#"#!/bin/sh
set -eu
state="$(dirname "$0")"
if [ "$1" = --check-validity ]; then
  shift 3
  for path in "$@"; do
    grep -qxF "$path" "$state/valid" || echo "$path"
  done
  exit 0
fi
if [ "$1 $3" = "--add-root --realise" ]; then
  grep -qxF "$4" "$state/valid" "$state/public"
  : > "$2"
  exit 0
fi
test "$1 $2" = "--option substituters"
test "$4 $5 $6" = "--option require-sigs true"
test "$7 $8 $9" = "--option trusted-public-keys "
shift 9
test "$1 $3" = "--add-root --realise"
if ! grep -qxF "$4" "$state/valid"; then
  name="${4#/nix/store/}"
  cache="$state/scratch/flake-inputs"
  file="nar/${name%%-*}.nar.zst"
  grep -qxF "StorePath: $4" "$cache/${name%%-*}.narinfo"
  grep -qxF "URL: $file" "$cache/${name%%-*}.narinfo"
  grep -qxF "content of $4" "$cache/$file"
  echo "$4" >> "$state/valid"
fi
: > "$2"
"#;

    struct FakeNars(std::collections::BTreeMap<&'static str, Result<String, tonic::Code>>);

    impl crate::flake_inputs::NarSource for FakeNars {
        fn fetch(
            &self,
            store_path: &str,
            target: &std::path::Path,
        ) -> impl Future<Output = Result<u64, tonic::Status>> {
            std::future::ready(match self.0.get(store_path) {
                Some(Ok(content)) => std::fs::write(target, content)
                    .map(|()| u64::try_from(content.len()).unwrap())
                    .map_err(tonic::Status::from),
                Some(Err(code)) => Err(tonic::Status::new(*code, "refused")),
                None => Err(tonic::Status::not_found("absent")),
            })
        }
    }

    #[test]
    fn a_lock_file_names_the_store_path_of_each_input_once() {
        let inputs = crate::flake_inputs::parse_lock(LOCK.as_bytes()).unwrap();
        let paths: Vec<&str> = inputs.iter().map(|input| input.store_path.as_str()).collect();
        assert_eq!(paths, [SYSTEMS, CRANE]);
        assert_eq!(
            crate::flake_inputs::narinfo(&inputs[1], "nar/x.nar.zst", 7),
            format!(
                "StorePath: {CRANE}\nURL: nar/x.nar.zst\nCompression: zstd\n\
                 NarHash: sha256:1mcyv0i7iic0m20d6vz2vjpv48s64cchls7w90p1slajalma4awz\n\
                 NarSize: 7\nReferences: \n\
                 CA: fixed:r:sha256:1mcyv0i7iic0m20d6vz2vjpv48s64cchls7w90p1slajalma4awz\n"
            )
        );
        for bad in ["{", r#"{"nodes":{"a":{"locked":{"narHash":"sha256-AAAA"}}}}"#] {
            assert!(crate::flake_inputs::parse_lock(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    async fn prefetch(
        valid: &str,
        public: &str,
        nars: FakeNars,
        archive: &str,
    ) -> (crate::flake_inputs::Counts, String) {
        let temp = crate::nix::TempDirGuard::create("garimpo-flake-inputs").unwrap();
        let root = temp.path();
        let scratch = root.join("scratch");
        std::fs::create_dir(&scratch).unwrap();
        std::fs::write(root.join("valid"), valid).unwrap();
        std::fs::write(root.join("public"), public).unwrap();
        for (name, script) in [("nix-store", NIX_STORE), ("nix", archive)] {
            std::fs::write(root.join(name), script).unwrap();
            let executable = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(root.join(name), executable).unwrap();
        }
        let path = crate::secrets::WorkerRuntimeEnv::from_host_minimal().path;
        let nix_binary = root.join("nix").to_string_lossy().into_owned();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let prefetch = crate::flake_inputs::Prefetch {
            nars,
            nix_binary: &nix_binary,
            source: root,
            scratch: &scratch,
            env: &[("PATH".to_owned(), path)],
            stage_timeout: crate::flake_inputs::STAGE_TIMEOUT,
            shutdown: &shutdown,
        };
        let inputs = crate::flake_inputs::parse_lock(LOCK.as_bytes()).unwrap();
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            shutdown.clone(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let counts = prefetch.run(&inputs, &logs, &mut stopper).await.unwrap();
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        let kept = std::fs::read_dir(scratch.join("flake-input-roots")).unwrap().count();
        assert_eq!(kept, inputs.len() - counts.missing, "every fetched input has a root");
        (counts, String::from_utf8(log).unwrap())
    }

    const NEVER: &str = "#!/bin/sh\necho 'the network was used' >&2\nexit 1\n";

    fn archive_that_fetches(path: &str) -> String {
        format!("#!/bin/sh\necho {path} >> \"$(dirname \"$0\")/valid\"\n")
    }

    #[tokio::test]
    async fn a_deploy_takes_its_inputs_from_garimpo_without_the_network() {
        let nars = FakeNars([(CRANE, Ok(format!("content of {CRANE}\n")))].into());
        let (counts, log) = prefetch(&format!("{SYSTEMS}\n"), "", nars, NEVER).await;
        assert_eq!(
            counts,
            crate::flake_inputs::Counts {
                in_store: 1,
                from_garimpo: 1,
                from_binary_cache: 0,
                from_source: 0,
                missing: 0
            }
        );
        assert!(!log.contains("the network was used"), "{log}");
        assert!(
            log.contains("2 locked, 1 already in the store, 1 from garimpo, 0 from a public"),
            "{log}"
        );
    }

    #[tokio::test]
    async fn an_input_that_garimpo_lacks_or_that_nix_refuses_comes_from_its_source() {
        for answer in [
            Ok("something else\n".to_owned()),
            Err(tonic::Code::NotFound),
            Err(tonic::Code::Unimplemented),
        ] {
            let nars = FakeNars([(CRANE, answer.clone())].into());
            let archive = archive_that_fetches(CRANE);
            let (counts, log) = prefetch(&format!("{SYSTEMS}\n"), "", nars, &archive).await;
            assert_eq!((counts.from_garimpo, counts.from_source), (0, 1), "{answer:?}: {log}");
            assert_eq!(counts.missing, 0, "{answer:?}: {log}");
        }
    }

    #[tokio::test]
    async fn garimpo_still_sends_the_inputs_after_one_that_it_cannot_send() {
        for code in [tonic::Code::OutOfRange, tonic::Code::Internal, tonic::Code::DataLoss] {
            let content = Ok(format!("content of {CRANE}\n"));
            let nars = FakeNars([(SYSTEMS, Err(code)), (CRANE, content)].into());
            let (counts, log) = prefetch("", &format!("{SYSTEMS}\n"), nars, NEVER).await;
            assert_eq!((counts.from_garimpo, counts.from_binary_cache), (1, 1), "{code}: {log}");
            assert!(log.contains(&format!("could not send flake input {SYSTEMS}")), "{log}");
        }
    }

    struct StalledNars;

    impl crate::flake_inputs::NarSource for StalledNars {
        fn fetch(
            &self,
            _store_path: &str,
            _target: &std::path::Path,
        ) -> impl Future<Output = Result<u64, tonic::Status>> {
            std::future::pending()
        }
    }

    #[tokio::test]
    async fn a_stage_that_ran_out_of_time_leaves_the_rest_to_the_next_one() {
        let temp = crate::nix::TempDirGuard::create("garimpo-flake-stage").unwrap();
        let nix_binary = temp.path().join("nix").to_string_lossy().into_owned();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let prefetch = crate::flake_inputs::Prefetch {
            nars: StalledNars,
            nix_binary: &nix_binary,
            source: temp.path(),
            scratch: temp.path(),
            env: &[],
            stage_timeout: std::time::Duration::ZERO,
            shutdown: &shutdown,
        };
        let inputs = crate::flake_inputs::parse_lock(LOCK.as_bytes()).unwrap();
        let (logs, mut receiver) = crate::upload::channel();
        let cache = prefetch.download(&inputs, &logs).await.unwrap();
        assert!(!cache.join("3wgddllhk35g2vr8ybjczx2lkqnrsjw5.narinfo").exists());
        let (_, bytes, _) = receiver.recv().await.unwrap();
        let log = String::from_utf8(bytes).unwrap();
        assert!(log.contains("did not send every flake input within"), "{log}");
        let left = prefetch.keep(&inputs, crate::flake_inputs::Origin::BinaryCaches).await;
        assert_eq!(left, inputs);
    }

    #[tokio::test]
    async fn a_public_binary_cache_is_asked_before_the_source() {
        let nars = FakeNars([(CRANE, Ok(format!("content of {CRANE}\n")))].into());
        let (counts, log) = prefetch("", &format!("{SYSTEMS}\n"), nars, NEVER).await;
        assert_eq!((counts.from_garimpo, counts.from_binary_cache), (1, 1), "{log}");
        assert_eq!((counts.from_source, counts.missing), (0, 0), "{log}");
    }

    #[tokio::test]
    async fn a_deploy_goes_on_when_an_input_stays_unavailable() {
        let nars = FakeNars(std::collections::BTreeMap::new());
        let (counts, log) = prefetch(&format!("{SYSTEMS}\n"), "", nars, NEVER).await;
        assert_eq!((counts.in_store, counts.missing), (1, 1));
        assert!(log.contains("the network was used"), "{log}");
        assert!(log.contains("1 not fetched"), "{log}");
    }

    fn synthetic_inputs(count: usize) -> Vec<crate::flake_inputs::LockedInput> {
        let mut inputs: Vec<crate::flake_inputs::LockedInput> = (0..count)
            .map(|index| {
                let mut nar_sha256 = [0_u8; 32];
                let bytes = u64::try_from(index).unwrap().to_le_bytes();
                nar_sha256[..8].copy_from_slice(&bytes);
                crate::flake_inputs::LockedInput {
                    store_path: crate::flake_inputs::source_store_path(&nar_sha256),
                    nar_sha256,
                }
            })
            .collect();
        inputs.sort();
        inputs
    }

    #[derive(Default)]
    struct SlowNars {
        plans: std::collections::BTreeMap<String, (std::time::Duration, Option<tonic::Code>)>,
        started: std::sync::atomic::AtomicUsize,
        in_flight: std::sync::atomic::AtomicUsize,
        in_flight_peak: std::sync::atomic::AtomicUsize,
    }

    struct InFlight<'a>(&'a std::sync::atomic::AtomicUsize);

    impl Drop for InFlight<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl crate::flake_inputs::NarSource for SlowNars {
        async fn fetch(
            &self,
            store_path: &str,
            target: &std::path::Path,
        ) -> Result<u64, tonic::Status> {
            self.started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let active = self.in_flight.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            let _in_flight = InFlight(&self.in_flight);
            self.in_flight_peak.fetch_max(active, std::sync::atomic::Ordering::SeqCst);
            let (delay, refusal) = self.plans[store_path];
            tokio::time::sleep(delay).await;
            if let Some(code) = refusal {
                return Err(tonic::Status::new(code, "refused"));
            }
            tokio::fs::write(target, store_path).await?;
            Ok(u64::try_from(store_path.len()).unwrap())
        }
    }

    struct Downloaded {
        nars: SlowNars,
        sent: Vec<crate::flake_inputs::LockedInput>,
        log: String,
        elapsed: std::time::Duration,
    }

    async fn download_slowly(
        inputs: &[crate::flake_inputs::LockedInput],
        stage_timeout: std::time::Duration,
        plan: impl Fn(usize) -> (std::time::Duration, Option<tonic::Code>),
    ) -> Downloaded {
        let temp = crate::nix::TempDirGuard::create("garimpo-flake-downloads").unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let plans = inputs
            .iter()
            .enumerate()
            .map(|(index, input)| (input.store_path.clone(), plan(index)))
            .collect();
        let prefetch = crate::flake_inputs::Prefetch {
            nars: SlowNars { plans, ..SlowNars::default() },
            nix_binary: "nix",
            source: temp.path(),
            scratch: temp.path(),
            env: &[],
            stage_timeout,
            shutdown: &shutdown,
        };
        let (logs, mut receiver) = crate::upload::channel();
        let started_at = tokio::time::Instant::now();
        let cache = prefetch.download(inputs, &logs).await.unwrap();
        let elapsed = started_at.elapsed();
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        let sent = inputs
            .iter()
            .filter(|input| cache.join(crate::flake_inputs::narinfo_file(input)).is_file())
            .cloned()
            .collect();
        Downloaded { nars: prefetch.nars, sent, log: String::from_utf8(log).unwrap(), elapsed }
    }

    #[tokio::test(start_paused = true)]
    async fn downloads_overlap_up_to_their_limit() {
        const DELAY: std::time::Duration = std::time::Duration::from_secs(1);
        let in_flight_max = crate::flake_inputs::DOWNLOAD_CONCURRENCY.get();
        let inputs = synthetic_inputs(in_flight_max * 2);
        let mut downloaded =
            download_slowly(&inputs, crate::flake_inputs::STAGE_TIMEOUT, |_| (DELAY, None)).await;
        assert_eq!(*downloaded.nars.in_flight_peak.get_mut(), in_flight_max);
        assert_eq!(*downloaded.nars.started.get_mut(), inputs.len());
        assert_eq!(downloaded.sent, inputs);
        assert_eq!(downloaded.log, "");
        assert!(downloaded.elapsed >= DELAY * 2, "{:?}", downloaded.elapsed);
        assert!(downloaded.elapsed < DELAY * 3, "{:?}", downloaded.elapsed);
    }

    #[tokio::test(start_paused = true)]
    async fn downloads_end_with_the_stage_and_keep_what_was_sent() {
        let stage_timeout = std::time::Duration::from_secs(10);
        let inputs = synthetic_inputs(crate::flake_inputs::DOWNLOAD_CONCURRENCY.get() * 2);
        let mut downloaded = download_slowly(&inputs, stage_timeout, |index| {
            (if index < 2 { stage_timeout / 10 } else { stage_timeout * 2 }, None)
        })
        .await;
        assert_eq!(*downloaded.nars.in_flight.get_mut(), 0);
        assert_eq!(downloaded.sent, inputs[..2]);
        let log = downloaded.log;
        assert_eq!(log.matches("did not send every flake input within").count(), 1, "{log}");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(downloaded.elapsed >= stage_timeout, "{:?}", downloaded.elapsed);
        assert!(downloaded.elapsed < stage_timeout * 2, "{:?}", downloaded.elapsed);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_of_the_whole_deploy_ends_the_downloads_in_flight() {
        const DELAY: std::time::Duration = std::time::Duration::from_secs(1);
        let in_flight_max = crate::flake_inputs::DOWNLOAD_CONCURRENCY.get();
        let inputs = synthetic_inputs(in_flight_max * 2);
        let mut downloaded =
            download_slowly(&inputs, crate::flake_inputs::STAGE_TIMEOUT, |index| {
                if index == 0 {
                    (DELAY, Some(tonic::Code::PermissionDenied))
                } else {
                    (DELAY * 10, None)
                }
            })
            .await;
        assert_eq!(*downloaded.nars.started.get_mut(), in_flight_max);
        assert_eq!(*downloaded.nars.in_flight.get_mut(), 0);
        assert_eq!(downloaded.sent, []);
        let log = downloaded.log;
        assert!(log.contains(&format!("send flake input {}", inputs[0].store_path)), "{log}");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(downloaded.elapsed < DELAY * 2, "{:?}", downloaded.elapsed);
    }

    const WAITING_NIX_STORE: &str = r#"#!/bin/sh
set -eu
state="$(dirname "$0")"
while [ "$1" != "--add-root" ]; do
  shift
done
root="$2"
path="$4"
name="${path#/nix/store/}"
: > "$state/active/$name"
trap 'rm -f "$state/active/$name"' EXIT
ls "$state/active" | wc -l >> "$state/active-counts"
: > "$state/started/$name"
wanted="$(cat "$state/started-before-exit")"
if [ "$path" = "$(cat "$state/slowest")" ]; then
  wanted=$((wanted + 1))
fi
tries=0
while [ "$(ls "$state/started" | wc -l)" -lt "$wanted" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 1000 ]
  sleep 0.01
done
grep -qxF "$path" "$state/valid"
: > "$root"
"#;

    #[tokio::test]
    async fn realisations_overlap_up_to_their_limit_and_leave_the_rest_in_order() {
        let in_flight_max = crate::flake_inputs::KEEP_CONCURRENCY.get();
        let inputs = synthetic_inputs(in_flight_max * 2);
        let (refused, valid) = inputs.split_at(in_flight_max);
        let temp = crate::nix::TempDirGuard::create("garimpo-flake-realise").unwrap();
        let root = temp.path();
        let scratch = root.join("scratch");
        for directory in ["scratch", "active", "started"] {
            std::fs::create_dir(root.join(directory)).unwrap();
        }
        let valid_paths: String =
            valid.iter().flat_map(|input| [input.store_path.as_str(), "\n"]).collect();
        std::fs::write(root.join("valid"), valid_paths).unwrap();
        std::fs::write(root.join("slowest"), &inputs[0].store_path).unwrap();
        std::fs::write(root.join("started-before-exit"), in_flight_max.to_string()).unwrap();
        std::fs::write(root.join("nix-store"), WAITING_NIX_STORE).unwrap();
        std::fs::set_permissions(root.join("nix-store"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let path = crate::secrets::WorkerRuntimeEnv::from_host_minimal().path;
        let nix_binary = root.join("nix").to_string_lossy().into_owned();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let prefetch = crate::flake_inputs::Prefetch {
            nars: FakeNars(std::collections::BTreeMap::new()),
            nix_binary: &nix_binary,
            source: root,
            scratch: &scratch,
            env: &[("PATH".to_owned(), path)],
            stage_timeout: crate::flake_inputs::STAGE_TIMEOUT,
            shutdown: &shutdown,
        };

        let left = prefetch.keep(&inputs, crate::flake_inputs::Origin::BinaryCaches).await;
        assert_eq!(left, refused);
        let counts = std::fs::read_to_string(root.join("active-counts")).unwrap();
        let counts: Vec<usize> = counts.lines().map(|line| line.trim().parse().unwrap()).collect();
        assert_eq!(counts.len(), inputs.len());
        assert_eq!(counts.into_iter().max(), Some(in_flight_max));
        let kept = std::fs::read_dir(scratch.join("flake-input-roots")).unwrap().count();
        assert_eq!(kept, valid.len());

        let cache = root.join("cache");
        std::fs::create_dir(&cache).unwrap();
        let (sent, not_sent) = valid.split_at(1);
        std::fs::write(cache.join(crate::flake_inputs::narinfo_file(&sent[0])), "").unwrap();
        std::fs::remove_file(root.join("active-counts")).unwrap();
        let left = prefetch.keep(valid, crate::flake_inputs::Origin::Garimpo(&cache)).await;
        assert_eq!(left, not_sent);
        let counts = std::fs::read_to_string(root.join("active-counts")).unwrap();
        assert_eq!(counts.lines().count(), 1, "Nix is asked only for what garimpo sent");
    }
}
