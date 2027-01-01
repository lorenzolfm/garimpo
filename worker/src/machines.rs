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
    access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Access {
    Served { url: String },
    Unserved,
    Revoked,
}

impl Machine {
    fn served_url(&self) -> Option<&str> {
        match &self.access {
            Access::Served { url } => Some(url),
            Access::Unserved | Access::Revoked => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machines(Vec<Machine>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served<'lease> {
    pub name: &'lease str,
    pub url: String,
    pub public_key: &'lease str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheOrigin(String);

impl CacheOrigin {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let origin = raw.trim_end_matches('/');
        let uri = origin.parse::<tonic::codegen::http::Uri>().ok()?;
        let authority = uri.authority()?;
        let valid = matches!(uri.scheme_str(), Some("http" | "https"))
            && !authority.as_str().contains('@')
            && !authority.host().is_empty()
            && (authority.as_str() == authority.host()
                || matches!(authority.port_u16(), Some(1..)))
            && uri.path() == "/"
            && uri.query().is_none()
            && !origin.contains(['#', ' ', '\n', '\r', '\t']);
        valid.then(|| Self(origin.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn rewrite(&self, leased_url: &str) -> Option<String> {
        let uri = leased_url.parse::<tonic::codegen::http::Uri>().ok()?;
        uri.authority()?;
        if uri.query().is_some() || leased_url.contains(['#', ' ', '\n', '\r', '\t']) {
            return None;
        }
        Some(format!("{}{}", self.0, uri.path()))
    }
}

#[must_use]
pub fn reachable_url(leased_url: &str, cache_origin: Option<&CacheOrigin>) -> Option<String> {
    match cache_origin {
        Some(origin) => origin.rewrite(leased_url),
        None => Some(leased_url.to_owned()),
    }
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
    cache_origin: Option<&CacheOrigin>,
) -> Vec<Served<'lease>> {
    let cache_key = cache.public_key.split_once(':').map_or("", |(name, _)| name);
    machines
        .iter()
        .take(MACHINES_MAX)
        .filter_map(|machine| {
            let Some(crate::proto::cache_machine::Access::ServedUrl(url)) = &machine.access else {
                return None;
            };
            let key = crate::cache_push::SigningKey::parse(&machine.public_key)?;
            let valid = is_key_text(&machine.public_key)
                && key.name() != cache_key
                && crate::job::is_valid_server_name(&machine.name, KEY_NAME_BYTES_MAX)
                && *url == format!("{}/machines/{}", cache.url, machine.name);
            if !valid {
                return None;
            }
            Some(Served {
                name: &machine.name,
                url: reachable_url(url, cache_origin)?,
                public_key: &machine.public_key,
            })
        })
        .collect()
}

impl Machines {
    #[must_use]
    pub fn parse(
        machines: &[crate::proto::CacheMachine],
        cache_origin: Option<&CacheOrigin>,
    ) -> Self {
        let parsed = machines.iter().take(MACHINES_MAX).filter_map(|machine| {
            let key = crate::cache_push::SigningKey::parse(&machine.public_key);
            if key.is_none() {
                tracing::warn!(machine = machine.name, "ignoring a machine with an invalid key");
            }
            Some(Machine {
                name: machine.name.clone(),
                key: key?,
                access: match &machine.access {
                    Some(crate::proto::cache_machine::Access::ServedUrl(url)) => {
                        reachable_url(url, cache_origin)
                            .map_or(Access::Unserved, |url| Access::Served { url })
                    },
                    Some(crate::proto::cache_machine::Access::Revoked(())) => Access::Revoked,
                    Some(crate::proto::cache_machine::Access::Unserved(())) | None => {
                        Access::Unserved
                    },
                },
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
    unasked: Option<String>,
}

impl Origins {
    fn of(machines: &Machines, closure: &[crate::cache_push::LocalPathInfo]) -> Self {
        let mut origins = Self::default();
        for info in closure {
            let Some(machine) = machines.signer(info) else { continue };
            let paths = match machine.access {
                Access::Revoked => &mut origins.revoked,
                Access::Served { .. } | Access::Unserved => &mut origins.built,
            };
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
        let unasked = self.unasked.iter().map(|error| {
            format!("could not ask every cache which of this job's outputs it has: {error}")
        });
        built.chain(published).chain(unasked).collect()
    }

    #[must_use]
    pub fn refusal(&self) -> Option<String> {
        if self.revoked.is_empty() {
            return None;
        }
        let machines: Vec<String> =
            self.revoked.keys().map(|machine| format!("`{machine}`")).collect();
        let paths: Vec<&str> = self.revoked.values().flatten().map(String::as_str).collect();
        let shown = &paths[..paths.len().min(LISTED_PATHS_MAX)];
        let scope = if shown.len() < paths.len() {
            format!(" This command covers {} of {} paths.", shown.len(), paths.len())
        } else {
            String::new()
        };
        Some(format!(
            "this job's outputs contain Nix builds of a machine that was revoked ({}). Delete \
             them and what was built with them from this worker's Nix store, then run the job \
             again.{scope} Garimpo's docs/worker.md has a command that deletes everything the \
             machine built.\n\nnix-store --delete $(nix-store --query --referrers-closure {})",
            machines.join(", "),
            shown.join(" ")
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
    if let Some(cache_url) = cache_url
        && let Err(error) =
            find_published(machines, cache_url, built, cwd, env, shutdown, &mut origins.published)
                .await
    {
        origins.unasked = Some(error);
    }
    Ok(origins)
}

async fn find_published(
    machines: &Machines,
    cache_url: &str,
    built: &crate::cache_push::Built,
    cwd: &std::path::Path,
    env: &[(String, String)],
    shutdown: &tokio_util::sync::CancellationToken,
    published: &mut PathsByMachine,
) -> Result<(), String> {
    let mut caches = vec![(None, cache_url)];
    for machine in &machines.0 {
        if let Some(url) = machine.served_url() {
            caches.push((Some(machine.name.as_str()), url));
        }
    }
    if caches.len() == 1 {
        return Ok(());
    }
    let mut absent = built.outputs.absent.clone();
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
            published.insert(machine.to_owned(), available);
        }
    }
    Ok(())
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
            access: Some(if revoked {
                crate::proto::cache_machine::Access::Revoked(())
            } else {
                crate::proto::cache_machine::Access::Unserved(())
            }),
        }
    }

    #[test]
    fn origins_come_from_valid_signatures_and_a_revoked_machine_refuses_the_job() {
        let machines = crate::machines::Machines::parse(
            &[machine("desktop", 1, false), machine("laptop", 2, true)],
            None,
        );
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
    fn the_refusal_of_many_revoked_builds_stays_short() {
        let paths: Vec<String> = (0..crate::cache_push::CACHE_PUSH_CLOSURE_PATHS_MAX)
            .map(|index| format!("/nix/store/{index:032}-built"))
            .collect();
        let refusal = |count: usize| {
            let revoked = [("laptop".to_owned(), paths[..count].to_vec())].into();
            crate::machines::Origins { revoked, ..Default::default() }.refusal().unwrap()
        };
        let all = refusal(paths.len());
        assert!(all.len() < 4_096, "{}", all.len());
        assert!(all.contains("covers 20 of 65536 paths"), "{all}");
        assert!(all.ends_with(&format!("{})", paths[19])), "{all}");
        assert!(!refusal(20).contains("covers"));
    }

    #[tokio::test]
    async fn an_unreachable_cache_does_not_hide_the_builds_of_a_revoked_machine() {
        let path = |name: &str| format!("/nix/store/{}-{name}", "1".repeat(32));
        let mut desktop = machine("desktop", 1, false);
        desktop.access = Some(crate::proto::cache_machine::Access::ServedUrl(
            "http://cache.test/cache/main/machines/desktop".to_owned(),
        ));
        let machines =
            crate::machines::Machines::parse(&[desktop, machine("laptop", 2, true)], None);
        let mut invocation = crate::cache_push::extract_nix_invocation(&[]);
        invocation.nix_binary = "/nonexistent/nix".to_owned();
        let built = crate::cache_push::Built {
            outputs: crate::cache_push::Outputs {
                invocation,
                roots: vec![path("laptop")],
                absent: vec![path("absent")],
            },
            closure: vec![info(&path("laptop"), Some(("laptop-1", 2)))],
        };
        let origins = crate::machines::find_origins(
            &machines,
            Some("http://cache.test/cache/main"),
            &built,
            &std::env::temp_dir(),
            &[],
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(origins.refusal().unwrap().contains(&path("laptop")));
        let lines = origins.lines();
        assert!(lines[0].starts_with("could not ask every cache"), "{lines:?}");
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn long_lists_of_paths_are_cut() {
        let paths: Vec<String> = (0..25).map(|index| format!("p{index}")).collect();
        let text = crate::machines::listed(&paths);
        assert!(text.ends_with("\n  p19\n  and 5 more"), "{text}");
        assert!(crate::machines::listed(&paths[..20]).ends_with("\n  p19"));
    }

    #[test]
    fn cache_origin_override_rewrites_served_machine_urls_consistently() {
        let mut desktop = machine("desktop", 1, false);
        desktop.access = Some(crate::proto::cache_machine::Access::ServedUrl(
            "http://garimpo.default.svc.cluster.local:8083/cache/main/machines/desktop".to_owned(),
        ));
        let mut spoofed = machine("evil", 2, false);
        spoofed.access = Some(crate::proto::cache_machine::Access::ServedUrl(
            "http://other.example/cache/main/machines/evil".to_owned(),
        ));
        let cache = crate::proto::CacheSubstituter {
            url: "http://garimpo.default.svc.cluster.local:8083/cache/main".to_owned(),
            public_key: machine("main", 3, false).public_key.replace("main-1:", "main:"),
        };
        let list = [desktop.clone(), spoofed];
        let origin = crate::machines::CacheOrigin::parse("https://cache.tail.ts.net").unwrap();
        let served = crate::machines::served(&list, &cache, Some(&origin));
        assert_eq!(served.len(), 1);
        assert_eq!(served[0].name, "desktop");
        assert_eq!(served[0].url, "https://cache.tail.ts.net/cache/main/machines/desktop");
        assert_eq!(served[0].public_key, desktop.public_key);

        let mut malformed = desktop.clone();
        malformed.access = Some(crate::proto::cache_machine::Access::ServedUrl(
            "http://garimpo.default.svc.cluster.local:8083/cache/main?machines=desktop".to_owned(),
        ));
        let parsed = crate::machines::Machines::parse(&[desktop, malformed], Some(&origin));
        assert_eq!(parsed.0[1].access, crate::machines::Access::Unserved);
        assert_eq!(
            parsed.0[0].served_url(),
            Some("https://cache.tail.ts.net/cache/main/machines/desktop")
        );
    }
}
