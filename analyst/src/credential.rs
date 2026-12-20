use std::io::Read as _;
use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::fs::PermissionsExt as _;

const CREDENTIAL_FILE: &str = "credential";
const TOKEN_BYTES_MAX: usize = 256;
const TOKEN_TEXT_BYTES_MAX: usize = TOKEN_BYTES_MAX + 1;
const PAIR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Debug)]
pub enum Error {
    StateDir(std::path::PathBuf, std::io::Error),
    Read(std::path::PathBuf, std::io::Error),
    Write(std::path::PathBuf, std::io::Error),
    NotAToken(std::path::PathBuf),
    NoCredential(std::path::PathBuf),
    PairedToken,
    Stdin(std::io::Error),
    NoTokenOnStdin,
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StateDir(path, error) => {
                write!(formatter, "failed to make {}: {error}", path.display())
            },
            Self::Read(path, error) => {
                write!(formatter, "failed to read {}: {error}", path.display())
            },
            Self::Write(path, error) => {
                write!(formatter, "failed to write {}: {error}", path.display())
            },
            Self::NotAToken(path) => write!(formatter, "{} doesn't hold a token", path.display()),
            Self::NoCredential(path) => write!(
                formatter,
                "{} doesn't exist yet; pass --token-file with the token that `garimpo admin \
                 analyst create` shows",
                path.display()
            ),
            Self::PairedToken => formatter.write_str("garimpo answered without a credential"),
            Self::Stdin(error) => write!(formatter, "failed to read the token on stdin: {error}"),
            Self::NoTokenOnStdin => formatter.write_str("stdin doesn't hold a token"),
        }
    }
}

impl std::error::Error for Error {}

fn token(text: &str) -> Option<zeroize::Zeroizing<String>> {
    let token = text.trim();
    let printable = token.bytes().all(|byte| byte.is_ascii_graphic());
    (!token.is_empty() && token.len() <= TOKEN_BYTES_MAX && printable)
        .then(|| zeroize::Zeroizing::new(token.to_owned()))
}

fn read_token(input: impl std::io::Read) -> std::io::Result<Option<zeroize::Zeroizing<String>>> {
    let limit = TOKEN_TEXT_BYTES_MAX + 1;
    let mut text = zeroize::Zeroizing::new(Vec::with_capacity(limit));
    let limit = u64::try_from(limit)
        .unwrap_or_else(|error| unreachable!("a token is a few bytes: {error}"));
    input.take(limit).read_to_end(&mut text)?;
    if text.len() > TOKEN_TEXT_BYTES_MAX {
        return Ok(None);
    }
    Ok(std::str::from_utf8(&text).ok().and_then(token))
}

fn read(path: &std::path::Path) -> Result<zeroize::Zeroizing<String>, Error> {
    std::fs::File::open(path)
        .and_then(read_token)
        .map_err(|error| Error::Read(path.to_owned(), error))?
        .ok_or_else(|| Error::NotAToken(path.to_owned()))
}

fn save(path: &std::path::Path, token: &str) -> std::io::Result<()> {
    let partial = path.with_extension("partial");
    match std::fs::remove_file(&partial) {
        Ok(()) => {},
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(error),
    }
    let mut file =
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&partial)?;
    file.write_all(token.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    std::fs::rename(&partial, path)
}

#[derive(Clone)]
pub struct Bearer(tonic::metadata::MetadataValue<tonic::metadata::Ascii>);

impl Bearer {
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let header = zeroize::Zeroizing::new(format!("Bearer {}", token(text)?.as_str()));
        let mut value: tonic::metadata::MetadataValue<_> = header.parse().ok()?;
        value.set_sensitive(true);
        Some(Self(value))
    }
}

impl tonic::service::Interceptor for Bearer {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        request.metadata_mut().insert("authorization", self.0.clone());
        Ok(request)
    }
}

pub fn save_token(token_file: &std::path::Path, input: impl std::io::Read) -> Result<(), Error> {
    let token = read_token(input).map_err(Error::Stdin)?.ok_or(Error::NoTokenOnStdin)?;
    save(token_file, &token).map_err(|error| Error::Write(token_file.to_owned(), error))
}

fn load(state_dir: &std::path::Path, path: &std::path::Path) -> Result<Option<Bearer>, Error> {
    let fail = |error| Error::StateDir(state_dir.to_owned(), error);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(state_dir).map_err(fail)?;
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Read(path.to_owned(), error)),
    };
    if metadata.permissions().mode() & 0o077 != 0 {
        tracing::warn!(path = %path.display(), "others could read the credential");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| Error::Write(path.to_owned(), error))?;
    }
    Bearer::new(&read(path)?).ok_or_else(|| Error::NotAToken(path.to_owned())).map(Some)
}

async fn pair(
    channel: &tonic::transport::Channel,
    pairing_token: &str,
) -> Result<crate::proto::AnalystServicePairResponse, tonic::Status> {
    let mut client =
        crate::proto::analyst_service_client::AnalystServiceClient::new(channel.clone());
    let mut request = tonic::Request::new(crate::proto::AnalystServicePairRequest {
        pairing_token: pairing_token.to_owned(),
    });
    request.set_timeout(PAIR_TIMEOUT);
    Ok(client.pair(request).await?.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    TokenFile,
    Token,
    NewToken,
    Garimpo,
}

impl std::fmt::Display for Need {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::TokenFile => {
                "not paired yet: waiting for the token file, with the token that `garimpo admin \
                 analyst create` shows"
            },
            Self::Token => "not paired yet: waiting, as the token file doesn't hold a token",
            Self::NewToken => {
                "not paired yet: garimpo refused the token, so waiting for a new one in the file"
            },
            Self::Garimpo => "not paired yet: garimpo didn't answer, so trying again",
        })
    }
}

pub async fn load_or_pair(
    state_dir: &std::path::Path,
    token_file: Option<&std::path::Path>,
    channel: &tonic::transport::Channel,
    look_every: std::time::Duration,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<Option<Bearer>, Error> {
    assert!(!look_every.is_zero(), "a wait without a pause would spin");
    let path = state_dir.join(CREDENTIAL_FILE);
    if let Some(bearer) = load(state_dir, &path)? {
        return Ok(Some(bearer));
    }
    let Some(token_file) = token_file else {
        return Err(Error::NoCredential(path));
    };
    let mut refused = None;
    let mut told = None;
    while !stop.is_cancelled() {
        let need = match read(token_file) {
            Err(Error::Read(_, error)) if error.kind() == std::io::ErrorKind::NotFound => {
                Need::TokenFile
            },
            Err(Error::NotAToken(_)) => Need::Token,
            Err(error) => return Err(error),
            Ok(pairing_token) if refused.as_ref() == Some(&pairing_token) => Need::NewToken,
            Ok(pairing_token) => match pair(channel, &pairing_token).await {
                Ok(paired) => {
                    let bearer_token = zeroize::Zeroizing::new(paired.bearer_token);
                    let bearer = Bearer::new(&bearer_token).ok_or(Error::PairedToken)?;
                    save(&path, &bearer_token)
                        .map_err(|error| Error::Write(path.clone(), error))?;
                    let path = path.display();
                    tracing::info!(name = paired.name, %path, "paired, and saved the credential");
                    return Ok(Some(bearer));
                },
                Err(status) => {
                    let retry = crate::agent::may_succeed_later(status.code());
                    if !retry || told != Some(Need::Garimpo) {
                        tracing::warn!(%status, "failed to pair");
                    }
                    if retry {
                        Need::Garimpo
                    } else {
                        refused = Some(pairing_token);
                        Need::NewToken
                    }
                },
            },
        };
        if told.replace(need) != Some(need) {
            tracing::warn!(token_file = %token_file.display(), "{need}");
        }
        tokio::select! {
            biased;
            () = stop.cancelled() => {},
            () = tokio::time::sleep(look_every) => {},
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn a_saved_credential_is_private_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("analyst-credential-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("credential");
        for token in ["gana_first", "gana_second"] {
            crate::credential::save(&path, token).unwrap();
            assert_eq!(crate::credential::read(&path).unwrap().as_str(), token);
        }
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        for refused in [&b"two words"[..], b"gana_\xff", &[b'x'; 1024]] {
            std::fs::write(&path, refused).unwrap();
            let read = crate::credential::read(&path);
            assert!(matches!(read, Err(crate::credential::Error::NotAToken(_))), "{refused:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_token_on_stdin_is_saved_whole_or_not_at_all() {
        let name = format!("analyst-save-token-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let longest = "x".repeat(crate::credential::TOKEN_BYTES_MAX);
        let long = format!("{longest}x");
        let cut = format!("{}ganp_token\n", " ".repeat(crate::credential::TOKEN_BYTES_MAX - 4));
        for refused in ["", "\n", "two words\n", &long, &cut] {
            let saved = crate::credential::save_token(&path, refused.as_bytes());
            assert!(matches!(saved, Err(crate::credential::Error::NoTokenOnStdin)), "{refused:?}");
            assert!(!path.exists());
        }
        for token in [longest.as_str(), "ganp_token"] {
            crate::credential::save_token(&path, format!("{token}\n").as_bytes()).unwrap();
            assert_eq!(crate::credential::read(&path).unwrap().as_str(), token);
        }
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_bearer_is_one_printable_word() {
        assert!(crate::credential::Bearer::new("gana_x\n").is_some());
        for refused in ["", " ", "a b", "a\u{e9}"] {
            assert!(crate::credential::Bearer::new(refused).is_none(), "{refused:?}");
        }
    }
}
