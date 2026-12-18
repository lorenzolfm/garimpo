pub mod import;
pub mod retention;
pub mod store;

pub async fn bootstrap(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    path: &std::path::Path,
) -> Result<(), stop::Error> {
    use tokio::io::AsyncReadExt as _;
    const MAX_BYTES: u16 = 256;
    let mut secret = zeroize::Zeroizing::new(Vec::with_capacity(usize::from(MAX_BYTES) + 1));
    tokio::fs::File::open(path)
        .await?
        .take(u64::from(MAX_BYTES) + 1)
        .read_to_end(&mut secret)
        .await?;
    if secret.len() > usize::from(MAX_BYTES) {
        return Err("key file exceeds 256 bytes".into());
    }
    let key = str::from_utf8(&secret)?;
    database::within(
        database::Budget::of(1),
        features::nix_cache::bootstrap_cache(pool, cipher, key),
    )
    .await?;
    Ok(())
}
