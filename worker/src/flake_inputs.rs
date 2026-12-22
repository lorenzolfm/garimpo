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
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(2);
const DOWNLOAD_TRIES_MAX: u32 = 4;
const DOWNLOAD_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);
const SHARE_ARCHIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
const ARCHIVE_TRY_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
pub(crate) const STAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
const STORE_HASH_BYTES: usize = 20;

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
    let path = format!("/nix/store/{}-source", crate::cache_push::encode_nixbase32(&folded));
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
        for input in absent {
            let hash = store_hash(&input.store_path);
            let file = format!("nar/{hash}.nar.zst");
            let target = cache.join(&file);
            let fetch = self.nars.fetch(&input.store_path, &target);
            let Ok(fetched) = tokio::time::timeout_at(deadline, fetch).await else {
                let limit = crate::job::backoff_text(self.stage_timeout);
                logs.system(&format!("garimpo did not send every flake input within {limit}"))
                    .await;
                break;
            };
            match fetched {
                Ok(nar_size) => {
                    let info = narinfo(input, &file, nar_size);
                    tokio::fs::write(cache.join(format!("{hash}.narinfo")), info).await?;
                },
                Err(status) if status.code() == tonic::Code::NotFound => {},
                Err(status) => {
                    logs.system(&format!(
                        "garimpo could not send flake input {}: {} ({:?})",
                        input.store_path,
                        status.message(),
                        status.code()
                    ))
                    .await;
                    if !concerns_one_input(status.code()) {
                        break;
                    }
                },
            }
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
        let mut left = Vec::new();
        for input in inputs {
            let time_left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if time_left.is_zero() {
                left.push(input.clone());
                continue;
            }
            let hash = store_hash(&input.store_path);
            if let Origin::Garimpo(cache) = origin
                && !cache.join(format!("{hash}.narinfo")).is_file()
            {
                left.push(input.clone());
                continue;
            }
            let mut args = options.clone();
            args.extend([
                "--add-root".to_owned(),
                roots.join(hash).to_string_lossy().into_owned(),
                "--realise".to_owned(),
                input.store_path.clone(),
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
                Ok((status, ..)) if status.success() => {},
                Ok((status, _, stderr)) => {
                    let path = &input.store_path;
                    tracing::debug!(path, ?origin, %status, stderr, "Nix got no flake input");
                    left.push(input.clone());
                },
                Err(error) => {
                    tracing::warn!(path = input.store_path, %error, "could not keep a flake input");
                    left.push(input.clone());
                },
            }
        }
        left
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

fn store_hash(store_path: &str) -> &str {
    let name = store_path.strip_prefix("/nix/store/").unwrap_or(store_path);
    name.split_once('-').map_or(name, |(hash, _)| hash)
}

fn narinfo(input: &LockedInput, file: &str, nar_size: u64) -> String {
    let hash = crate::cache_push::encode_nixbase32(&input.nar_sha256);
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
            tokio::time::Instant::now() + std::time::Duration::from_mins(1),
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
}
