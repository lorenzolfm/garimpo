const MACHINES_MAX: usize = 64;
const LISTED_PATHS_MAX: usize = 20;
const KEY_NAME_BYTES_MAX: usize = 128;
const KEY_BASE64_BYTES: usize = 44;

const _: () = assert!(MACHINES_MAX > 0);
const _: () = assert!(LISTED_PATHS_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Machine {
    name: String,
    key: crate::cache_push::SigningKey,
    url: Option<String>,
    revoked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machines(Vec<Machine>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Served<'lease> {
    pub name: &'lease str,
    pub url: &'lease str,
    pub public_key: &'lease str,
}

fn is_key_text(text: &str) -> bool {
    text.split_once(':').is_some_and(|(name, key)| {
        !name.is_empty()
            && name.len() <= KEY_NAME_BYTES_MAX
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
            && key.len() == KEY_BASE64_BYTES
    })
}

#[must_use]
pub fn served<'lease>(
    machines: &'lease [crate::proto::CacheMachine],
    cache: &crate::proto::CacheSubstituter,
) -> Vec<Served<'lease>> {
    let cache_key = cache.public_key.split_once(':').map_or("", |(name, _)| name);
    machines
        .iter()
        .take(MACHINES_MAX)
        .filter(|machine| !machine.revoked)
        .filter_map(|machine| {
            let url = machine.url.as_deref()?;
            let key = crate::cache_push::SigningKey::parse(&machine.public_key)?;
            (is_key_text(&machine.public_key)
                && key.name() != cache_key
                && crate::job::is_valid_server_name(&machine.name, KEY_NAME_BYTES_MAX)
                && url == format!("{}/machines/{}", cache.url, machine.name))
            .then_some(Served { name: &machine.name, url, public_key: &machine.public_key })
        })
        .collect()
}

impl Machines {
    #[must_use]
    pub fn parse(machines: &[crate::proto::CacheMachine]) -> Self {
        let parsed = machines.iter().take(MACHINES_MAX).filter_map(|machine| {
            let key = crate::cache_push::SigningKey::parse(&machine.public_key);
            if key.is_none() {
                tracing::warn!(machine = machine.name, "ignoring a machine with an invalid key");
            }
            Some(Machine {
                name: machine.name.clone(),
                key: key?,
                url: machine.url.clone().filter(|_| !machine.revoked),
                revoked: machine.revoked,
            })
        });
        Self(parsed.collect())
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn signer(&self, info: &crate::cache_push::LocalPathInfo) -> Option<&Machine> {
        self.0.iter().find(|machine| machine.key.signature(info).is_some())
    }

    #[must_use]
    pub fn builder(&self, info: &crate::cache_push::LocalPathInfo) -> Option<&str> {
        self.signer(info).map(|machine| machine.name.as_str())
    }
}

type PathsByMachine = std::collections::BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origins {
    built: PathsByMachine,
    revoked: PathsByMachine,
    published: PathsByMachine,
}

impl Origins {
    fn of(machines: &Machines, closure: &[crate::cache_push::LocalPathInfo]) -> Self {
        let mut origins = Self::default();
        for info in closure {
            let Some(machine) = machines.signer(info) else { continue };
            let paths = if machine.revoked { &mut origins.revoked } else { &mut origins.built };
            paths.entry(machine.name.clone()).or_default().push(info.store_path.clone());
        }
        origins
    }

    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let built = self.built.iter().map(|(machine, paths)| {
            format!(
                "machine `{machine}` built {} of this job's Nix store paths, not CI:{}",
                paths.len(),
                listed(paths)
            )
        });
        let published = self.published.iter().map(|(machine, paths)| {
            format!(
                "nix accepted {} of this job's outputs without building or downloading them, \
                 because machine `{machine}` published them:{}",
                paths.len(),
                listed(paths)
            )
        });
        built.chain(published).collect()
    }

    #[must_use]
    pub fn refusal(&self) -> Option<String> {
        if self.revoked.is_empty() {
            return None;
        }
        let machines: Vec<String> =
            self.revoked.keys().map(|machine| format!("`{machine}`")).collect();
        let paths: Vec<&str> = self.revoked.values().flatten().map(String::as_str).collect();
        Some(format!(
            "this job's outputs contain Nix builds of a machine that was revoked ({}). Delete \
             them and what was built with them from this worker's Nix store, then run the job \
             again:\n\nnix-store --delete $(nix-store --query --referrers-closure {})",
            machines.join(", "),
            paths.join(" ")
        ))
    }
}

fn listed(paths: &[String]) -> String {
    let mut lines = vec![String::new()];
    lines.extend(paths.iter().take(LISTED_PATHS_MAX).cloned());
    if paths.len() > LISTED_PATHS_MAX {
        lines.push(format!("and {} more", paths.len() - LISTED_PATHS_MAX));
    }
    lines.join("\n  ")
}

pub async fn find_origins(
    machines: &Machines,
    cache_url: Option<&str>,
    built: &crate::cache_push::Built,
    cwd: &std::path::Path,
    env: &[(String, String)],
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Origins, String> {
    let (keys, closure) = (machines.clone(), built.closure.clone());
    let mut origins = tokio::task::spawn_blocking(move || Origins::of(&keys, &closure))
        .await
        .map_err(|error| format!("checking the signatures of the closure: {error}"))?;
    let mut absent = built.outputs.absent.clone();
    let Some(cache_url) = cache_url.filter(|_| machines.0.iter().any(|one| one.url.is_some()))
    else {
        return Ok(origins);
    };
    let caches = std::iter::once((None, cache_url)).chain(
        machines.0.iter().filter_map(|one| Some((Some(one.name.as_str()), one.url.as_deref()?))),
    );
    for (machine, url) in caches {
        if absent.is_empty() {
            break;
        }
        let available = crate::cache_push::query_available(
            &built.outputs.invocation.nix_binary,
            cwd,
            env,
            Some(url),
            &absent,
            crate::cache_push::PATH_INFO_TIMEOUT,
            shutdown,
        )
        .await?;
        absent.retain(|path| !available.contains(path));
        if let Some(machine) = machine
            && !available.is_empty()
        {
            origins.published.insert(machine.to_owned(), available);
        }
    }
    Ok(origins)
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use ed25519_dalek::Signer as _;

    fn info(path: &str, signer: Option<(&str, u8)>) -> crate::cache_push::LocalPathInfo {
        let mut info = crate::cache_push::LocalPathInfo {
            store_path: path.to_owned(),
            nar_sha256: [0; 32],
            nar_size: 1,
            references: Vec::new(),
            deriver: None,
            signatures: Vec::new(),
            ca: None,
        };
        if let Some((name, seed)) = signer {
            let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
            let fingerprint = format!("1;{path};sha256:{};1;", "0".repeat(52));
            let signature = key.sign(fingerprint.as_bytes()).to_bytes();
            let encoded = base64::engine::general_purpose::STANDARD.encode(signature);
            info.signatures = vec![format!("{name}:{encoded}")];
        }
        info
    }

    fn machine(name: &str, seed: u8, revoked: bool) -> crate::proto::CacheMachine {
        let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]).verifying_key();
        let encoded = base64::engine::general_purpose::STANDARD.encode(key.to_bytes());
        crate::proto::CacheMachine {
            name: name.to_owned(),
            public_key: format!("{name}-1:{encoded}"),
            url: None,
            revoked,
        }
    }

    #[test]
    fn origins_come_from_valid_signatures_and_a_revoked_machine_refuses_the_job() {
        let machines = crate::machines::Machines::parse(&[
            machine("desktop", 1, false),
            machine("laptop", 2, true),
        ]);
        let path = |name: &str| format!("/nix/store/{}-{name}", "1".repeat(32));
        let ci = info(&path("ci"), None);
        let desktop = info(&path("desktop"), Some(("desktop-1", 1)));
        let forged = info(&path("forged"), Some(("desktop-1", 3)));
        let laptop = info(&path("laptop"), Some(("laptop-1", 2)));
        assert_eq!(machines.builder(&desktop), Some("desktop"));
        assert_eq!(machines.builder(&laptop), Some("laptop"));
        assert_eq!(machines.builder(&forged), None);

        let trusted =
            crate::machines::Origins::of(&machines, &[ci.clone(), desktop.clone(), forged]);
        assert_eq!(trusted.refusal(), None);
        assert_eq!(
            trusted.lines(),
            [format!(
                "machine `desktop` built 1 of this job's Nix store paths, not CI:\n  {}",
                path("desktop")
            )]
        );
        let revoked = crate::machines::Origins::of(&machines, &[ci, desktop, laptop]);
        let refusal = revoked.refusal().unwrap();
        assert!(refusal.contains("`laptop`") && refusal.contains(&path("laptop")), "{refusal}");
        assert!(!refusal.contains("desktop"), "{refusal}");
    }

    #[test]
    fn long_lists_of_paths_are_cut() {
        let paths: Vec<String> = (0..25).map(|index| format!("p{index}")).collect();
        let text = crate::machines::listed(&paths);
        assert!(text.ends_with("\n  p19\n  and 5 more"), "{text}");
        assert!(crate::machines::listed(&paths[..20]).ends_with("\n  p19"));
    }
}
