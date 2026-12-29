mod commands;
mod databases;
mod environment;
mod keys;
mod leader;
mod migrate;
mod projects_file;
#[cfg(test)]
#[expect(
    clippy::pedantic,
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    dead_code,
    reason = "it is generated, and the tests call the clients"
)]
mod proto {
    tonic::include_proto!("garimpo.v1");

    pub(crate) mod admin {
        tonic::include_proto!("garimpo.admin.v1");
    }
}
mod serve;
mod shutdown;
#[cfg(test)]
mod testing;

use tracing::Instrument as _;

const _: () =
    assert!(garimpo::cron::FINISHED_WITHIN.as_secs() < crate::shutdown::WAIT_MIN.as_secs());

const _: () =
    assert!(garimpo::outbox::FINISHED_WITHIN.as_nanos() < crate::shutdown::WAIT_MIN.as_nanos());

const _: () = assert!(
    telemetry::EXPORT_TIMEOUT.as_nanos() + crate::shutdown::STDOUT_FLUSH_MIN.as_nanos()
        < crate::shutdown::FLUSH_MAX.as_nanos()
);

#[tokio::main]
async fn main() -> Result<std::process::ExitCode, Box<dyn std::error::Error>> {
    let command = match crate::commands::Command::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            use std::io::Write as _;
            drop(writeln!(std::io::stderr().lock(), "{error}"));
            return Ok(std::process::ExitCode::from(2));
        },
    };
    match command {
        crate::commands::Command::Help => {
            crate::commands::write_usage(&mut std::io::stdout().lock())?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Version => {
            crate::commands::write_version(&mut std::io::stdout().lock())?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Serve => {
            Box::pin(serve(crate::environment::Settings::read()?)).await
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Create) => {
            Box::pin(crate::commands::admin_create(crate::environment::Settings::read()?)).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Deactivate) => {
            crate::commands::admin_deactivate(crate::environment::Settings::read()?).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::RemovePasskeys) => {
            crate::commands::admin_remove_passkeys(crate::environment::Settings::read()?).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(command)) => {
            crate::commands::admin_mcp_token(crate::environment::Settings::read()?, command)
                .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Analyst(command)) => {
            crate::commands::admin_analyst(crate::environment::Settings::read()?, command).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::LoopsApply) => {
            crate::commands::admin_loops_apply(crate::environment::Settings::read()?).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Sentinel(command)) => {
            Box::pin(crate::commands::admin_sentinel(
                crate::environment::Settings::read()?,
                command,
            ))
            .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::PairingToken(
            crate::commands::PairingTokenCommand::Create(args),
        )) => {
            crate::commands::admin_pairing_token_create(
                crate::environment::Settings::read()?,
                args,
            )
            .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
            crate::commands::WorkerCommand::List,
        )) => {
            crate::commands::admin_worker_list(crate::environment::Settings::read()?).await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
            crate::commands::WorkerCommand::Revoke { machine },
        )) => {
            Box::pin(crate::commands::admin_worker_revoke(
                crate::environment::Settings::read()?,
                machine,
            ))
            .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
            crate::commands::WorkerCommand::Update(args),
        )) => {
            Box::pin(crate::commands::admin_worker_update(
                crate::environment::Settings::read()?,
                args,
            ))
            .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Insight(command)) => {
            Box::pin(crate::commands::admin_insight(
                crate::environment::Settings::read()?,
                command,
            ))
            .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Admin(crate::commands::AdminCommand::Cache(command)) => {
            Box::pin(crate::commands::admin_cache(crate::environment::Settings::read()?, command))
                .await?;
            Ok(std::process::ExitCode::SUCCESS)
        },
        crate::commands::Command::Sentinel(crate::commands::SentinelCommand::Sweep) => {
            let settings = crate::environment::SentinelSettings::read()?;
            Ok(crate::commands::sentinel_sweep(settings).await?)
        },
        crate::commands::Command::Integrations(command) => {
            crate::commands::integrations(command, &mut std::io::stdout()).await
        },
    }
}

async fn serve(
    settings: crate::environment::Settings,
) -> Result<std::process::ExitCode, Box<dyn std::error::Error>> {
    let crate::environment::Settings {
        grpc_socket,
        rest_socket,
        mcp_socket,
        mcp_runs_per_hour,
        admin_grpc_socket,
        cache,
        webhook,
        grafana_webhook_secret,
        github_app,
        projects_file,
        integrations_dir,
        sentinel,
        admin_hasher_slots,
        admin_error_floor,
        trusted_proxies,
        relying_party,
        console_url,
        console_probe,
        login,
        database_url,
        cipher,
        indexes,
        #[cfg(feature = "testing")]
        fast_enrolments,
        drain_window,
        migrate_wait,
        commit,
        telemetry,
        ca_cert_file,
    } = settings;
    if console_probe == crate::environment::ConsoleProbe::Verify {
        garimpo::console_probe::verify(&console_url, ca_cert_file.as_deref())
            .await
            .map_err(|error| format!("console probe failed: {error}"))?;
    }
    let notification_details_base_url = Some(console_url.to_string());
    let notification_ca_cert_file = github_app
        .as_ref()
        .and_then(|app| app.ca_cert_file.clone())
        .or_else(|| ca_cert_file.clone());
    let github_client = match github_app {
        Some(app) => {
            let github_details_base_url: garimpo::github::DetailsBaseUrl = console_url
                .as_str()
                .parse()
                .map_err(|error| format!("GARIMPO_CONSOLE_URL={console_url}: {error}"))?;
            Some(std::sync::Arc::new(
                garimpo::github::Client::new(
                    app.app_id,
                    app.private_key.into_exposed(),
                    app.api_base_url,
                    github_details_base_url,
                    app.ca_cert_file.as_deref(),
                )
                .map_err(|error| format!("github: {error}"))?,
            ))
        },
        None => None,
    };
    let notification_client = match garimpo::notifications::Client::from_system_roots(
        notification_ca_cert_file.as_deref(),
        notification_details_base_url,
    ) {
        Ok(client) => Some(std::sync::Arc::new(client)),
        Err(error) => {
            tracing::warn!(%error, "notification delivery client disabled");
            None
        },
    };
    let configured_sentinel = match sentinel {
        Some(sentinel_settings) => Some(
            crate::commands::build_configured_sentinel(&sentinel_settings, Some(&console_url))
                .map_err(|error| format!("sentinel: {error}"))?,
        ),
        None => None,
    };
    let (cipher, indexes) = (std::sync::Arc::new(cipher), std::sync::Arc::new(indexes));
    let grafana_connector = std::sync::Arc::new(garimpo::data_sources::GrafanaConnector::new(
        garimpo::github::client::SharedTls::new(ca_cert_file.as_deref()),
    ));
    let sentinel_config =
        configured_sentinel.as_ref().map(garimpo::sentinel::service::Configured::config);
    let sentinel_runtime = std::sync::Arc::new(garimpo::sentinel::service::SentinelRuntime::new(
        configured_sentinel,
        std::sync::Arc::clone(&grafana_connector),
        std::sync::Arc::clone(&cipher),
    ));
    let integration_configs = match &integrations_dir {
        Some(directory) => crate::commands::load_integrations(directory)?,
        None => features::integrations::Configs::default(),
    };
    let integration_source = features::integrations::Source {
        configs: std::sync::Arc::new(integration_configs),
        reader: std::sync::Arc::new(garimpo::integrations::Connector::new(
            garimpo::github::client::SharedTls::new(ca_cert_file.as_deref()),
            github_client.clone(),
        )),
    };
    let cron_integrations = std::sync::Arc::new(features::integrations::Source {
        configs: std::sync::Arc::clone(&integration_source.configs),
        reader: std::sync::Arc::clone(&integration_source.reader),
    });
    let crons = garimpo::crons::CRONS;
    #[cfg(feature = "testing")]
    let crons = if fast_enrolments { garimpo::crons::FAST_ENROLMENTS } else { crons };
    let schedule =
        garimpo::cron::Schedule::new(crons).map_err(|error| format!("crons: {error}"))?;
    let schedule = std::sync::Arc::new(schedule);
    let outbox = garimpo::outbox::Outbox::new(garimpo::messages::HANDLERS)
        .map_err(|error| format!("outbox: {error}"))?;

    let databases = crate::databases::Databases::build(database_url.expose());
    drop(database_url);

    let telemetry = telemetry::init(telemetry)?;
    let mut watches = garimpo::watch::Builder::new();
    let run_watch = watches.hub::<features::ci_watch::RunWatch>();
    let job_logs_watch = watches.hub::<features::ci_watch::JobLogsWatch>();
    let watches = watches.build();
    let (job_logs, log_waker) = features::job_logs::new();
    let admin = handlers::grpc::admin::AdminState {
        database: databases.admin.pool(),
        cipher: std::sync::Arc::clone(&cipher),
        indexes: std::sync::Arc::clone(&indexes),
        hasher: std::sync::Arc::new(password::Hasher::new(admin_hasher_slots)),
        error_floor: admin_error_floor,
        trusted_proxies: std::sync::Arc::new(trusted_proxies),
        relying_party: std::sync::Arc::new(relying_party),
        login,
        schedule: std::sync::Arc::clone(&schedule),
        commit,
    };
    let clone_token_minter: Option<std::sync::Arc<dyn features::github::CloneTokenMinter>> =
        github_client.as_ref().map(|client| {
            let cloned = std::sync::Arc::clone(client);
            let minter: std::sync::Arc<dyn features::github::CloneTokenMinter> = cloned;
            minter
        });
    let accessible_repo_lister: Option<std::sync::Arc<dyn features::github::AccessibleRepoLister>> =
        github_client.as_ref().map(|client| {
            let cloned = std::sync::Arc::clone(client);
            let lister: std::sync::Arc<dyn features::github::AccessibleRepoLister> = cloned;
            lister
        });
    let repo_file_fetcher: Option<std::sync::Arc<dyn features::github::RepoFileFetcher>> =
        github_client.as_ref().map(|client| {
            let cloned = std::sync::Arc::clone(client);
            let fetcher: std::sync::Arc<dyn features::github::RepoFileFetcher> = cloned;
            fetcher
        });
    let context_file_reader: Option<
        std::sync::Arc<dyn features::analyses::context_files::ContextFileReader>,
    > = github_client.as_ref().map(|client| {
        let cloned = std::sync::Arc::clone(client);
        let reader: std::sync::Arc<dyn features::analyses::context_files::ContextFileReader> =
            cloned;
        reader
    });
    let issue_opener: Option<std::sync::Arc<dyn features::insights::IssueOpener>> =
        github_client.as_ref().map(|client| {
            let cloned = std::sync::Arc::clone(client);
            let opener: std::sync::Arc<dyn features::insights::IssueOpener> = cloned;
            opener
        });
    let mcp_state = handlers::mcp::McpState::new(databases.public.pool(), cipher.clone())
        .with_writes(features::mcp::WriteSettings {
            runs_per_hour: mcp_runs_per_hour,
            trigger: github_client.clone().zip(webhook.as_ref()).map(|(github, config)| {
                features::mcp::TriggerSettings {
                    github,
                    repo_file_fetcher: repo_file_fetcher.clone(),
                    trusted_senders: config.trusted_senders.clone(),
                }
            }),
            commit,
        })
        .with_signals(grafana_connector.clone())
        .with_integrations(integration_source.clone())
        .with_inbox(features::inbox::detail::Surroundings {
            config: sentinel_config.clone(),
            base_url: Some(console_url.as_str().to_owned()),
            can_file: issue_opener.is_some(),
        });
    let cache_cipher = std::sync::Arc::clone(&cipher);
    let cache_store = match cache.as_ref() {
        Some(crate::environment::CacheSettings { dir, .. }) => {
            let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
            store.ensure_ready()?;
            Some(store)
        },
        None => None,
    };
    let nar_writer: Option<std::sync::Arc<dyn features::nix_cache::NarWriter>> =
        cache_store.as_ref().map(|store| {
            let cloned = std::sync::Arc::clone(store);
            let writer: std::sync::Arc<dyn features::nix_cache::NarWriter> = cloned;
            writer
        });
    let nar_reader: Option<std::sync::Arc<dyn features::nix_cache::NarReader>> =
        cache_store.as_ref().map(|store| {
            let cloned = std::sync::Arc::clone(store);
            let reader: std::sync::Arc<dyn features::nix_cache::NarReader> = cloned;
            reader
        });
    let sentinel_sweeper: std::sync::Arc<dyn features::sentinel::SweepRunner> =
        std::sync::Arc::<garimpo::sentinel::service::SentinelRuntime>::clone(&sentinel_runtime);
    let retention = cache
        .as_ref()
        .zip(cache_store.clone())
        .map(|(settings, store)| (store, settings.retention));
    let notification_sender: Option<
        std::sync::Arc<dyn features::notifications::NotificationSender>,
    > = notification_client.as_ref().map(|client| {
        let cloned = std::sync::Arc::clone(client);
        let sender: std::sync::Arc<dyn features::notifications::NotificationSender> = cloned;
        sender
    });
    let notification_delivery = notification_client.map(|client| {
        garimpo::notifications::Delivery { client, cipher: std::sync::Arc::clone(&cipher) }
    });
    let webhook_trusted_senders = std::sync::Arc::new(
        webhook.as_ref().map_or_else(features::github::TrustedSenders::default_owner, |settings| {
            settings.trusted_senders.clone()
        }),
    );
    let webhook_recovery = github_client.clone().zip(webhook.as_ref()).map(|(github, _)| {
        garimpo::webhook_recovery::Source {
            github,
            trusted_senders: std::sync::Arc::clone(&webhook_trusted_senders),
        }
    });
    let pull_request_sync_github: Option<
        std::sync::Arc<dyn features::pull_request_sync::PullRequestLister>,
    > = github_client.as_ref().map(|client| {
        let cloned = std::sync::Arc::clone(client);
        let lister: std::sync::Arc<dyn features::pull_request_sync::PullRequestLister> = cloned;
        lister
    });
    let cron_signals = Some(garimpo::cron::Signals {
        cipher: std::sync::Arc::clone(&cipher),
        reader: grafana_connector.clone(),
    });
    let mut state = handlers::state::AppState {
        cache_url: cache.as_ref().and_then(|settings| settings.url.clone()),
        database: databases.public.pool(),
        cipher,
        indexes,
        commit,
        run_watch,
        job_logs_watch,
        job_logs,
        clone_token_minter,
        accessible_repo_lister,
        repo_file_fetcher,
        context_file_reader,
        issue_opener,
        nar_writer,
        nar_reader,
        cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
        cache_machine_max_bytes: cache
            .as_ref()
            .map_or(features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT, |settings| {
                settings.retention.machines().max_bytes()
            }),
        grafana_webhook_secret: grafana_webhook_secret
            .map(|secret| std::sync::Arc::new(secret.into_exposed())),
        sentinel_config,
        sentinel_sweeper: Some(sentinel_sweeper),
        signal_reader: Some(grafana_connector.clone()),
        integrations: Some(integration_source),
        data_source_connector: grafana_connector,
        notification_sender,
        webhook_trusted_senders,
    };
    let ran = 'ran: {
        let failed = |error: &dyn std::fmt::Display| {
            stopped(error);
            Ran::Failed { flush_by: tokio::time::Instant::now() + crate::shutdown::FLUSH_MAX }
        };

        let mut signals = match crate::shutdown::Signals::new() {
            Ok(signals) => signals,
            Err(error) => break 'ran failed(&format!("signals: {error}")),
        };
        let acquired = tokio::select! {
            biased;
            signal = signals.next() => {
                break 'ran failed(&format!("{} during the boot", signal.name()))
            },
            () = tokio::time::sleep(migrate_wait.get()) => {
                break 'ran failed(&format!(
                    "MIGRATE_WAIT_SECONDS={}: the migrations' lock was held for all of it",
                    migrate_wait.get().as_secs(),
                ))
            },
            acquired = databases.sessions.acquire(database_runtime::lock::Lock::Migrations) => {
                acquired
            },
        };
        let held = match acquired {
            Ok(held) => held,
            Err(error) => break 'ran failed(&format!("the migrations' lock: {error}")),
        };
        let capacity = tokio::select! {
            biased;
            signal = signals.next() => {
                break 'ran failed(&format!("{} during the boot", signal.name()))
            },
            capacity = crate::databases::check_capacity(&databases.sessions) => capacity,
        };
        if let Err(error) = capacity {
            break 'ran failed(&error);
        }
        let ran = match held.migrate().await {
            Ok(ran) => ran,
            Err(error) => break 'ran failed(&error),
        };
        for version in &ran {
            tracing::info!(%version, "migration run");
        }
        tracing::info!(count = ran.len(), "migrated");
        let checked = tokio::select! {
            biased;
            signal = signals.next() => {
                break 'ran failed(&format!("{} during the boot", signal.name()))
            },
            checked = keys::check(&databases.public, &*state.cipher, &state.indexes) => checked,
        };
        match checked {
            Ok(checked) => tracing::info!(?checked, "the keys are the database's"),
            Err(error) => break 'ran failed(&error),
        }
        let admins = databases.admin.pool();
        let swept = tokio::select! {
            biased;
            signal = signals.next() => {
                break 'ran failed(&format!("{} during the boot", signal.name()))
            },
            swept = database::within(
                database::Budget::of(1),
                features::admin_login::end_sessions(&admins),
            )
            .instrument(tracing::info_span!("no-login session sweep")) => swept,
        };
        match swept {
            Ok(0) => {},
            Ok(count) => tracing::info!(count, "ended the sessions opened without a login"),
            Err(error) => {
                break 'ran failed(&format!("ending the sessions opened without a login: {error}"));
            },
        }
        if let features::admin_login::Login::None { admin } = login {
            tracing::warn!(
                admin = %*admin,
                "GARIMPO_LOGIN=none: whoever reaches the web app acts as this admin"
            );
        }
        if let Some(path) = cache.as_ref().and_then(|settings| settings.signing_key_file.as_ref())
            && let Err(error) =
                garimpo::cache::bootstrap(&databases.public.pool(), state.cipher.as_ref(), path)
                    .await
        {
            break 'ran failed(&format!("CACHE_SIGNING_KEY_FILE: {error}"));
        }
        let projects_watch = match projects_file {
            Some(path) => {
                let synced = tokio::select! {
                    biased;
                    signal = signals.next() => {
                        break 'ran failed(&format!("{} during the boot", signal.name()))
                    },
                    synced = crate::projects_file::sync_boot(
                        &databases.public,
                        &path,
                        github_client.as_deref(),
                    ) => synced,
                };
                match synced {
                    Ok(initial) => Some((path, initial)),
                    Err(error) => break 'ran failed(&error),
                }
            },
            None => None,
        };
        if github_client.is_some() {
            let pool = databases.public.pool();
            let queued = tokio::select! {
                biased;
                signal = signals.next() => {
                    break 'ran failed(&format!("{} during the boot", signal.name()))
                },
                queued = database::within(
                    database::Budget::of(1),
                    features::projects::enqueue_unsynced_config_syncs(&pool),
                ) => queued,
            };
            match queued {
                Ok(enqueued) => {
                    if enqueued > 0 {
                        tracing::info!(enqueued, "queued project config syncs");
                    }
                },
                Err(error) => {
                    break 'ran failed(&format!("queueing project config syncs: {error}"));
                },
            }
        }
        let bind_all = async {
            let grpc = bind("gRPC", "GRPC_SOCKET", grpc_socket).await?;
            let rest = bind("REST", "REST_SOCKET", rest_socket).await?;
            let mcp = bind("MCP", "MCP_SOCKET", mcp_socket).await?;
            let admin_grpc = bind("admin gRPC", "ADMIN_GRPC_SOCKET", admin_grpc_socket).await?;
            let webhook_listener = match webhook {
                Some(crate::environment::WebhookSettings { socket, secret, trusted_senders }) => {
                    let listener = bind("webhook", "WEBHOOK_SOCKET", socket).await?;
                    Some((
                        listener,
                        handlers::rest::webhook::WebhookState {
                            badges: databases.badges.pool(),
                            database: databases.public.pool(),
                            secret: std::sync::Arc::new(secret.into_exposed()),
                            trusted_senders: std::sync::Arc::new(trusted_senders),
                        },
                    ))
                },
                None => None,
            };
            let cache_listener = match (cache, cache_store) {
                (
                    Some(crate::environment::CacheSettings { socket: Some(socket), .. }),
                    Some(store),
                ) => {
                    let listener = bind("cache", "CACHE_SOCKET", socket).await?;
                    let nar_reader: std::sync::Arc<dyn features::nix_cache::NarReader> = store;
                    Some((
                        listener,
                        handlers::rest::cache::CacheState {
                            database: databases.public.pool(),
                            cipher: cache_cipher,
                            nar_reader,
                        },
                    ))
                },
                _ => None,
            };
            Ok::<_, Box<dyn std::error::Error>>((
                grpc,
                rest,
                mcp,
                admin_grpc,
                webhook_listener,
                cache_listener,
            ))
        };
        let bound = tokio::select! {
            biased;
            signal = signals.next() => {
                break 'ran failed(&format!("{} during the boot", signal.name()))
            },
            bound = bind_all => bound,
        };
        let (grpc, rest, mcp, admin_grpc, webhook_listener, cache_listener) = match bound {
            Ok(listeners) => listeners,
            Err(error) => break 'ran failed(&error),
        };

        if let Some((listener, _)) = &cache_listener
            && state.cache_url.is_none()
        {
            let address = listener.local_addr().map_err(|error| error.to_string())?;
            if address.ip().is_unspecified() {
                tracing::warn!("set CACHE_URL to advertise a reachable cache origin to workers");
            } else {
                state.cache_url = Some(format!("http://{address}"));
            }
        }
        let mut tasks = stop::Tasks::new();
        if let Some((store, policy)) = retention {
            let pool = databases.public.pool();
            tasks.spawn("cache retention", |stop| {
                garimpo::cache::retention::run(pool, store, policy, stop)
            });
        }
        let listeners = serve::DrainedListeners { grpc, admin_grpc, rest };
        let (draining, drain) = serve::spawn_drained(&mut tasks, listeners, state, admin);
        let (leader_outbox, leader_reaper, leader_sessions, leader_draining) = (
            databases.outbox.clone(),
            databases.crons.clone(),
            databases.sessions.clone(),
            draining.clone(),
        );
        let (cron_context, crons_draining) = (
            garimpo::cron::Context {
                database: databases.crons.clone(),
                github: github_client.clone(),
                sentinel: Some(std::sync::Arc::clone(&sentinel_runtime)),
                signals: cron_signals,
                integrations: Some(cron_integrations),
            },
            draining,
        );
        tasks.spawn("crons", |stop| {
            garimpo::cron::run(schedule, cron_context, crons_draining, stop)
        });
        let outbox_context = garimpo::outbox::Context {
            database: databases.outbox.clone(),
            github: github_client.clone(),
            notifications: notification_delivery,
            sentinel: Some(sentinel_runtime),
        };
        let outbox_sessions = databases.sessions.clone();
        let outbox_addresses = outbox.addresses();
        tasks.spawn("outbox", |stop| {
            garimpo::outbox::run(outbox, outbox_context, outbox_sessions, stop)
        });
        let (watch_database, watch_sessions) =
            (databases.public.clone(), databases.sessions.clone());
        tasks.spawn("watch", |stop| {
            garimpo::watch::run(watches, watch_database, watch_sessions, stop)
        });
        let log_waker_database = databases.public.pool();
        tasks.spawn("log waker", |stop| log_waker.run(log_waker_database, stop));
        tasks.spawn("MCP", |stop| serve::mcp(mcp, mcp_state, stop.closed()));
        if let Some((listener, webhook_state)) = webhook_listener {
            tasks.spawn("webhook", |stop| serve::webhook(listener, webhook_state, stop.closed()));
        }
        if let Some((listener, cache_state)) = cache_listener {
            tasks.spawn("cache", |stop| serve::cache(listener, cache_state, stop.closed()));
        }
        if let Some((path, initial)) = projects_watch {
            let projects_database = databases.public.clone();
            let projects_github = github_client;
            tasks.spawn("projects-file", |stop| {
                crate::projects_file::watch(projects_database, path, projects_github, initial, stop)
            });
        }
        tasks.spawn("leader", |stop| {
            leader::lead(
                leader_outbox,
                leader_reaper,
                webhook_recovery,
                pull_request_sync_github,
                leader_sessions,
                outbox_addresses,
                leader_draining,
                stop,
            )
        });

        let signal = tokio::select! {
            signal = signals.next() => signal,
            failure = tasks.failure() => break 'ran failed(&failure),
        };
        let signalled = tokio::time::Instant::now();
        let drain_seconds = drain_window.get().as_secs();
        tracing::info!(signal = signal.name(), drain_seconds, "draining");
        assert!(drain_window.get() <= crate::shutdown::DRAIN_MAX, "{:?}", drain_window.get());
        let window = tokio::time::sleep(drain_window.get());
        drain_and_stop(signalled, drain, window, tasks, &mut signals).await
    };
    let (code, flush_by) = match ran {
        Ran::Stopped { flush_by } => (std::process::ExitCode::SUCCESS, flush_by),
        Ran::Failed { flush_by } => (std::process::ExitCode::FAILURE, flush_by),
        Ran::Interrupted(signal) => {
            tracing::error!(signal = signal.name(), "a second signal, so the process exits now");
            let (exporters, stdout) = telemetry.split();
            let flush = crate::shutdown::STDOUT_FLUSH_MIN;
            drop(tokio::task::spawn_blocking(move || stdout.shutdown(flush)).await);
            std::mem::forget(exporters);
            std::process::exit(1);
        },
    };

    databases.close();
    let within = flush_by.saturating_duration_since(tokio::time::Instant::now());
    let otlp_within = within.saturating_sub(crate::shutdown::STDOUT_FLUSH_MIN);
    if otlp_within.is_zero() {
        tracing::warn!("no time left to flush the telemetry");
    }
    let (exporters, stdout) = telemetry.split();
    let flushed = tokio::task::spawn_blocking(move || exporters.shutdown(otlp_within)).await;
    match flushed {
        Ok(Ok(())) => {},
        Ok(Err(error)) => {
            tracing::warn!(target: telemetry::STDOUT_ALONE, %error, "telemetry left unexported");
        },
        Err(error) => {
            tracing::warn!(target: telemetry::STDOUT_ALONE, %error, "telemetry's shutdown failed");
        },
    }
    let left = flush_by
        .saturating_duration_since(tokio::time::Instant::now())
        .max(crate::shutdown::STDOUT_FLUSH_MIN);
    drop(tokio::task::spawn_blocking(move || stdout.shutdown(left)).await);
    Ok(code)
}

#[derive(Debug)]
enum Ran {
    Stopped { flush_by: tokio::time::Instant },
    Failed { flush_by: tokio::time::Instant },
    Interrupted(crate::shutdown::Signal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    RanItsCourse,
    CutShort,
}

async fn drain_and_stop(
    signalled: tokio::time::Instant,
    drain: stop::Drain,
    window: impl Future<Output = ()>,
    mut tasks: stop::Tasks,
    signals: &mut crate::shutdown::Signals,
) -> Ran {
    let flush_by = signalled + crate::shutdown::SHUTDOWN_MAX;
    drop(drain);
    let window = tokio::select! {
        () = window => Window::RanItsCourse,
        signal = signals.next() => return Ran::Interrupted(signal),
        failure = tasks.failure() => {
            stopped(&failure);
            Window::CutShort
        },
    };

    let stopping = tasks.stop();

    let waited = tokio::select! {
        waited = stopping.wait(signalled + crate::shutdown::FINISHED_BY) => waited,
        signal = signals.next() => return Ran::Interrupted(signal),
    };
    ended(window, waited, flush_by)
}

fn ended(
    window: Window,
    waited: Result<(), stop::Failures>,
    flush_by: tokio::time::Instant,
) -> Ran {
    match waited {
        Ok(()) => match window {
            Window::RanItsCourse => Ran::Stopped { flush_by },
            Window::CutShort => Ran::Failed { flush_by },
        },
        Err(failures) => {
            for failure in failures.iter() {
                stopped(failure);
            }
            Ran::Failed { flush_by }
        },
    }
}

fn stopped(error: &dyn std::fmt::Display) {
    tracing::error!(%error, "stopped");
}

async fn bind(
    server: &str,
    variable: &str,
    address: std::net::SocketAddr,
) -> Result<tokio::net::TcpListener, Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| format!("{variable}={address}: {error}"))?;
    let bound = listener.local_addr().map_err(|error| format!("{variable}={address}: {error}"))?;
    tracing::info!(address = %bound, "{server} listening");
    Ok(listener)
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn the_run_stops_well_only_if_the_window_ran_its_course_and_every_task_finished() {
        let flush_by = tokio::time::Instant::now();

        let ran = crate::ended(crate::Window::RanItsCourse, Ok(()), flush_by);
        assert!(matches!(ran, crate::Ran::Stopped { flush_by: by } if by == flush_by));
        let ran = crate::ended(crate::Window::CutShort, Ok(()), flush_by);
        assert!(matches!(ran, crate::Ran::Failed { flush_by: by } if by == flush_by));
        for window in [crate::Window::RanItsCourse, crate::Window::CutShort] {
            let mut tasks = stop::Tasks::new();
            tasks.spawn("REST", |_| async { Err("refused".into()) });
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            let failures = tasks.stop().wait(deadline).await.unwrap_err();
            let ran = crate::ended(window, Err(failures), flush_by);
            assert!(
                matches!(ran, crate::Ran::Failed { flush_by: by } if by == flush_by),
                "{window:?}"
            );
        }
    }
}
