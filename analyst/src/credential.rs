use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::fs::PermissionsExt as _;

const CREDENTIAL_FILE: &str = "credential";
const TOKEN_BYTES_MAX: usize = 256;
const PAIR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Debug)]
pub enum Error {
    StateDir(std::path::PathBuf, std::io::Error),
    Read(std::path::PathBuf, std::io::Error),
    Write(std::path::PathBuf, std::io::Error),
    NotAToken(std::path::PathBuf),
    NoCredential(std::path::PathBuf),
    Pair(tonic::Status),
    PairedToken,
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
            Self::Pair(status) => write!(formatter, "pairing failed: {}", status.message()),
            Self::PairedToken => formatter.write_str("garimpo answered without a credential"),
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

fn read(path: &std::path::Path) -> Result<zeroize::Zeroizing<String>, Error> {
    let text = std::fs::read_to_string(path)
        .map(zeroize::Zeroizing::new)
        .map_err(|error| Error::Read(path.to_owned(), error))?;
    token(&text).ok_or_else(|| Error::NotAToken(path.to_owned()))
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

pub async fn load_or_pair(
    state_dir: &std::path::Path,
    token_file: Option<&std::path::Path>,
    channel: &tonic::transport::Channel,
) -> Result<Bearer, Error> {
    let fail = |error| Error::StateDir(state_dir.to_owned(), error);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(state_dir).map_err(fail)?;
    let path = state_dir.join(CREDENTIAL_FILE);
    match std::fs::metadata(&path) {
        Ok(metadata) => {
            if metadata.permissions().mode() & 0o077 != 0 {
                tracing::warn!(path = %path.display(), "others could read the credential");
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|error| Error::Write(path.clone(), error))?;
            }
            return Bearer::new(&read(&path)?).ok_or(Error::NotAToken(path));
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(Error::Read(path, error)),
    }
    let Some(token_file) = token_file else {
        return Err(Error::NoCredential(path));
    };
    let pairing_token = read(token_file)?;
    let mut client =
        crate::proto::analyst_service_client::AnalystServiceClient::new(channel.clone());
    let mut request = tonic::Request::new(crate::proto::AnalystServicePairRequest {
        pairing_token: pairing_token.as_str().to_owned(),
    });
    request.set_timeout(PAIR_TIMEOUT);
    let paired = client.pair(request).await.map_err(Error::Pair)?.into_inner();
    let bearer_token = zeroize::Zeroizing::new(paired.bearer_token);
    let bearer = Bearer::new(&bearer_token).ok_or(Error::PairedToken)?;
    save(&path, &bearer_token).map_err(|error| Error::Write(path.clone(), error))?;
    tracing::info!(name = paired.name, path = %path.display(), "paired, and saved the credential");
    Ok(bearer)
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
        std::fs::write(&path, "two words").unwrap();
        assert!(crate::credential::read(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bearer_is_one_printable_word() {
        assert!(crate::credential::Bearer::new("gana_x\n").is_some());
        for refused in ["", " ", "a b", "a\u{e9}"] {
            assert!(crate::credential::Bearer::new(refused).is_none(), "{refused:?}");
        }
    }
}
