pub mod import;
pub mod retention;
pub mod store;

pub async fn bootstrap(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    path: &std::path::Path,
) -> Result<(), stop::Error> {
    let key = read_signing_key(path).await?;
    database::within(database::Budget::of(1), key.ensure_cache(pool, cipher)).await?;
    Ok(())
}

async fn read_signing_key(
    path: &std::path::Path,
) -> Result<features::nix_cache::BootstrapKey, stop::Error> {
    use std::io::Read as _;
    const KEY_FILE_BYTES_MAX: u16 = 256;
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        if !std::fs::metadata(&path)?.is_file() {
            return Err("expected a regular key file".into());
        }
        let limit = usize::from(KEY_FILE_BYTES_MAX) + 1;
        let mut secret = zeroize::Zeroizing::new(Vec::with_capacity(limit));
        let capacity = secret.capacity();
        assert!(capacity >= limit);
        std::fs::File::open(path)?
            .take(u64::from(KEY_FILE_BYTES_MAX) + 1)
            .read_to_end(&mut secret)?;
        assert_eq!(secret.capacity(), capacity);
        if secret.len() > usize::from(KEY_FILE_BYTES_MAX) {
            return Err(format!("key file exceeds {KEY_FILE_BYTES_MAX} bytes").into());
        }
        Ok(features::nix_cache::BootstrapKey::parse(str::from_utf8(&secret)?)?)
    })
    .await?
}
