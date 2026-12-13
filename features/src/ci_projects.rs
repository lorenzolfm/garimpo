use seal::Open as _;
use seal::Seal as _;

pub const LIST_LIMIT_DEFAULT: u16 = 100;
pub const LIST_LIMIT_MAX: u16 = 500;
pub const SECRETS_PER_PROJECT_MAX: u16 = database::queries::ci_projects::SECRETS_PER_PROJECT_MAX;

#[derive(Debug)]
pub enum SecretError {
    Database(database::Error),
    Seal(seal::SealError),
    Open(seal::OpenError),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => std::fmt::Display::fmt(error, formatter),
            Self::Seal(error) => std::fmt::Display::fmt(error, formatter),
            Self::Open(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for SecretError {}

impl From<database::Error> for SecretError {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn list_projects(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_projects::Project>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_projects::list_projects(connection, limit).await
    })
    .await
}

pub async fn upsert_project(
    pool: &database::Pool,
    input: &database::queries::ci_projects::UpsertProjectInput,
) -> Result<database::queries::ci_projects::UpsertProjectOutcome, database::Error> {
    let input = input.clone();
    pool.write(async move |connection| {
        database::queries::ci_projects::upsert_project(connection, &input).await
    })
    .await
}

pub async fn upsert_project_secret(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    project_id: database::types::ProjectId,
    name: &database::types::ci::SecretName,
    branch_pattern: &database::types::ci::BranchPattern,
    plaintext: &[u8],
) -> Result<database::queries::ci_projects::UpsertProjectSecretOutcome, SecretError> {
    if plaintext.is_empty() {
        return Err(SecretError::Seal(seal::SealError::Empty));
    }
    if plaintext.len() > database::types::ci::PROJECT_SECRET_PLAINTEXT_BYTES_MAX {
        return Err(SecretError::Seal(seal::SealError::TooLong));
    }
    let sealed: seal::Ciphertext<seal::Sensitive> =
        cipher.seal(plaintext).map_err(SecretError::Seal)?;
    let stored = database::types::SealedBytea::from(&sealed);
    let name = name.clone();
    let branch_pattern = branch_pattern.clone();
    let outcome = pool
        .write(async move |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_id,
                &name,
                &branch_pattern,
                &stored,
            )
            .await
        })
        .await?;
    Ok(outcome)
}

#[derive(Clone, PartialEq, Eq)]
pub struct DecryptedSecret {
    pub name: database::types::ci::SecretName,
    pub value: zeroize::Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for DecryptedSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("DecryptedSecret").field("name", &self.name).finish_non_exhaustive()
    }
}

pub(crate) fn decrypt_secrets(
    cipher: &seal::Cipher,
    stored: Vec<database::queries::ci_projects::StoredProjectSecret>,
) -> Result<Vec<DecryptedSecret>, seal::OpenError> {
    let mut resolved = Vec::with_capacity(stored.len());
    for secret in stored {
        let plaintext: Vec<u8> = cipher.open(&secret.ciphertext)?;
        resolved.push(DecryptedSecret {
            name: secret.meta.name,
            value: zeroize::Zeroizing::new(plaintext),
        });
    }
    Ok(resolved)
}

pub async fn resolve_secrets_for_deploy_ref(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    project_id: database::types::ProjectId,
    deploy_ref: &database::types::ci::DeployRef,
) -> Result<Vec<DecryptedSecret>, SecretError> {
    let limit =
        std::num::NonZeroU16::new(SECRETS_PER_PROJECT_MAX).unwrap_or_else(|| unreachable!());
    let deploy_ref = deploy_ref.clone();
    let stored = pool
        .read(async move |connection| {
            database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                connection,
                project_id,
                &deploy_ref,
                limit,
            )
            .await
        })
        .await?;
    decrypt_secrets(cipher, stored).map_err(SecretError::Open)
}
