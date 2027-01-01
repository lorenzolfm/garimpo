pub const RUNNER_CONTAINER_NAME: &str = "runner";
pub const DEFAULT_NODE_NAME: &str = "homelab-2";
pub const DEFAULT_PVC_NAME: &str = "garimpo-data";
pub const DEFAULT_NAMESPACE: &str = "default";
pub const DEFAULT_RUN_AS_USER: std::num::NonZeroU32 = crate::spec::nonzero_u32(65_532);
pub const DEFAULT_RUN_AS_GROUP: std::num::NonZeroU32 = crate::spec::nonzero_u32(65_532);
pub const DEFAULT_TTL_SECONDS_AFTER_FINISHED: u32 = 3_600;
pub const TTL_SECONDS_AFTER_FINISHED_MAX: u32 = 2_147_483_647;
pub const DEFAULT_TMP_SIZE_LIMIT_MIB: std::num::NonZeroU32 = crate::spec::nonzero_u32(256);
pub const DEFAULT_EPHEMERAL_STORAGE_MIB: std::num::NonZeroU32 = crate::spec::nonzero_u32(512);
pub const DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS: u32 = 30;
pub const ACTIVE_DEADLINE_GRACE_SECONDS: u32 = 120;
pub const ACTIVE_DEADLINE_SECONDS_MAX: u32 = crate::spec::DEFAULT_MAX_DEADLINE_SECONDS.get();
pub const IMAGE_PULL_SECRETS_MAX: usize = 8;

pub const APP_LABEL: &str = "app";
pub const APP_JOB_VALUE: &str = "garimpo-job";
pub const MANAGED_BY_LABEL: &str = "app.kubernetes.io/managed-by";
pub const MANAGED_BY_VALUE: &str = "garimpo";
pub const RUN_ID_LABEL: &str = "garimpo.io/run-id";
pub const PROJECT_LABEL: &str = "garimpo.io/project";
pub const TARGET_LABEL: &str = "garimpo.io/target";
pub const KIND_LABEL: &str = "garimpo.io/kind";
pub const COMMIT_REF_ANNOTATION: &str = "garimpo.io/commit-ref";

const LABEL_VALUE_MAX_LEN: usize = 63;
const CANONICAL_JOB_LABEL_COUNT: usize = 6;
const CANONICAL_JOB_LABEL_KEYS: [&str; CANONICAL_JOB_LABEL_COUNT] =
    [APP_LABEL, MANAGED_BY_LABEL, RUN_ID_LABEL, PROJECT_LABEL, TARGET_LABEL, KIND_LABEL];

const _: () = assert!(DEFAULT_TTL_SECONDS_AFTER_FINISHED <= TTL_SECONDS_AFTER_FINISHED_MAX);
const _: () = assert!(TTL_SECONDS_AFTER_FINISHED_MAX <= i32::MAX.cast_unsigned());
const _: () = assert!(LABEL_VALUE_MAX_LEN == 63);
const _: () = assert!(crate::spec::all_non_empty_and_distinct(&CANONICAL_JOB_LABEL_KEYS));
const _: () = assert!(ACTIVE_DEADLINE_GRACE_SECONDS > 0);
const _: () = assert!(ACTIVE_DEADLINE_GRACE_SECONDS > DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS);
const _: () = assert!(ACTIVE_DEADLINE_SECONDS_MAX == 86_400);
const _: () = assert!(ACTIVE_DEADLINE_GRACE_SECONDS < ACTIVE_DEADLINE_SECONDS_MAX);
const _: () = assert!(IMAGE_PULL_SECRETS_MAX > 0);

#[must_use]
pub const fn active_deadline_seconds(
    deadline_seconds: std::num::NonZeroU32,
) -> std::num::NonZeroU32 {
    assert!(deadline_seconds.get() <= ACTIVE_DEADLINE_SECONDS_MAX);
    let buffered = deadline_seconds.get().saturating_add(ACTIVE_DEADLINE_GRACE_SECONDS);
    let clamped = if buffered <= ACTIVE_DEADLINE_SECONDS_MAX {
        buffered
    } else {
        ACTIVE_DEADLINE_SECONDS_MAX
    };
    assert!(clamped >= deadline_seconds.get());
    assert!(clamped <= ACTIVE_DEADLINE_SECONDS_MAX);
    crate::spec::nonzero_u32(clamped)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum ImagePullPolicy {
    #[default]
    Always,
    IfNotPresent,
    Never,
}

impl ImagePullPolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::IfNotPresent => "IfNotPresent",
            Self::Never => "Never",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct K8sRunnerConfig {
    pub namespace: String,
    pub node_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority_class_name: Option<crate::spec::PriorityClassName>,
    pub pvc_name: String,
    pub run_as_user: std::num::NonZeroU32,
    pub run_as_group: std::num::NonZeroU32,
    pub ttl_seconds_after_finished: u32,
    pub tmp_size_limit_mib: std::num::NonZeroU32,
    #[serde(default = "crate::spec::mutation_tmp_limit")]
    pub mutation_tmp_size_limit_mib: std::num::NonZeroU32,
    pub image_pull_policy: ImagePullPolicy,
    #[serde(default)]
    pub image_pull_secrets: Vec<String>,
    pub budget: crate::spec::ResourceBudget,
}

impl Default for K8sRunnerConfig {
    fn default() -> Self {
        Self {
            namespace: DEFAULT_NAMESPACE.to_owned(),
            node_name: DEFAULT_NODE_NAME.to_owned(),
            priority_class_name: None,
            pvc_name: DEFAULT_PVC_NAME.to_owned(),
            run_as_user: DEFAULT_RUN_AS_USER,
            run_as_group: DEFAULT_RUN_AS_GROUP,
            ttl_seconds_after_finished: DEFAULT_TTL_SECONDS_AFTER_FINISHED,
            mutation_tmp_size_limit_mib: crate::spec::mutation_tmp_limit(),
            tmp_size_limit_mib: DEFAULT_TMP_SIZE_LIMIT_MIB,
            image_pull_policy: ImagePullPolicy::Always,
            image_pull_secrets: Vec::new(),
            budget: crate::spec::ResourceBudget::default(),
        }
    }
}

impl K8sRunnerConfig {
    pub fn validate(&self) -> Result<(), crate::error::RunnerError> {
        if let Err(reason) = crate::spec::validate_dns_label(&self.namespace) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "namespace",
                reason: reason.to_owned(),
            });
        }
        if let Err(reason) = crate::spec::validate_dns_subdomain(&self.node_name) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "node_name",
                reason: reason.to_owned(),
            });
        }
        if let Err(reason) = crate::spec::validate_dns_label(&self.pvc_name) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "pvc_name",
                reason: reason.to_owned(),
            });
        }
        if self.image_pull_secrets.len() > IMAGE_PULL_SECRETS_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "image_pull_secrets",
                reason: format!("must name at most {IMAGE_PULL_SECRETS_MAX} secrets"),
            });
        }
        for (index, secret) in self.image_pull_secrets.iter().enumerate() {
            if let Err(reason) = crate::spec::validate_dns_subdomain(secret) {
                return Err(crate::error::RunnerError::InvalidConfig {
                    field: "image_pull_secrets",
                    reason: reason.to_owned(),
                });
            }
            if self.image_pull_secrets[..index].contains(secret) {
                return Err(crate::error::RunnerError::InvalidConfig {
                    field: "image_pull_secrets",
                    reason: format!("names `{secret}` more than once"),
                });
            }
        }
        if self.ttl_seconds_after_finished > TTL_SECONDS_AFTER_FINISHED_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "ttl_seconds_after_finished",
                reason: format!(
                    "must be at most {TTL_SECONDS_AFTER_FINISHED_MAX} (Kubernetes int32 max)"
                ),
            });
        }
        if self.budget.max_deadline_seconds.get() > ACTIVE_DEADLINE_SECONDS_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "budget.max_deadline_seconds",
                reason: format!(
                    "must be at most {ACTIVE_DEADLINE_SECONDS_MAX} \
                     (Kubernetes activeDeadlineSeconds max)"
                ),
            });
        }
        Ok(())
    }
}

#[must_use]
pub fn sanitize_label_value(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(LABEL_VALUE_MAX_LEN));
    for ch in raw.chars() {
        if cleaned.len() >= LABEL_VALUE_MAX_LEN {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            cleaned.push(ch);
        } else {
            cleaned.push('-');
        }
    }
    let trimmed = cleaned.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
    let sanitized = if trimmed.is_empty() { "unknown".to_owned() } else { trimmed.to_owned() };
    assert_ne!(sanitized, "");
    assert!(sanitized.len() <= LABEL_VALUE_MAX_LEN);
    assert!(sanitized.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric));
    assert!(sanitized.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric));
    sanitized
}

#[must_use]
pub(crate) fn canonical_job_labels(
    spec: &crate::spec::RunSpec,
) -> [(&'static str, String); CANONICAL_JOB_LABEL_COUNT] {
    let labels = [
        (APP_LABEL, APP_JOB_VALUE.to_owned()),
        (MANAGED_BY_LABEL, MANAGED_BY_VALUE.to_owned()),
        (RUN_ID_LABEL, spec.run_id.to_string()),
        (PROJECT_LABEL, sanitize_label_value(&spec.project_slug)),
        (TARGET_LABEL, sanitize_label_value(&spec.target_name)),
        (KIND_LABEL, spec.kind.as_str().to_owned()),
    ];
    for ((key, value), expected_key) in labels.iter().zip(CANONICAL_JOB_LABEL_KEYS) {
        assert_eq!(*key, expected_key);
        assert_ne!(value, "");
        assert!(value.len() <= LABEL_VALUE_MAX_LEN);
        assert!(value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric));
        assert!(value.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric));
    }
    labels
}

pub fn build_job_manifest(
    spec: &crate::spec::RunSpec,
    config: &K8sRunnerConfig,
) -> Result<serde_json::Value, crate::error::RunnerError> {
    config.validate()?;
    spec.validate_for_k8s(&config.budget)?;

    let handle = crate::spec::JobHandle::for_run(spec.run_id);
    let uid = config.run_as_user.get();
    let gid = config.run_as_group.get();
    let tmp_limit = match spec.kind {
        crate::spec::RunKind::Fuzz => config.tmp_size_limit_mib.get(),
        crate::spec::RunKind::Mutation => config.mutation_tmp_size_limit_mib.get(),
    };
    let cpu = format!("{}m", spec.cpu_millicores.get());
    let memory = format!("{}Mi", spec.memory_mib.get());
    let data_mount = spec.data_mount_path.as_str();
    let ttl_seconds = i32::try_from(config.ttl_seconds_after_finished).unwrap_or(i32::MAX);
    let active_deadline = active_deadline_seconds(spec.deadline_seconds);

    assert!(uid > 0);
    assert!(gid > 0);
    assert!(tmp_limit > 0);
    assert!(active_deadline.get() >= spec.deadline_seconds.get());
    assert!(active_deadline.get() <= ACTIVE_DEADLINE_SECONDS_MAX);
    assert_ne!(data_mount, "/");
    assert_ne!(data_mount, "/tmp");

    let labels_map: serde_json::Map<String, serde_json::Value> = canonical_job_labels(spec)
        .into_iter()
        .map(|(key, value)| (key.to_owned(), serde_json::Value::String(value)))
        .collect();
    assert_eq!(labels_map.len(), CANONICAL_JOB_LABEL_COUNT);
    let labels = serde_json::Value::Object(labels_map);

    let mut env_entries: Vec<serde_json::Value> = crate::spec::build_runtime_env(
        spec,
        crate::spec::RuntimeEnvPaths {
            home: "/tmp".to_owned(),
            tmp_dir: "/tmp".to_owned(),
            data_dir: data_mount.to_owned(),
        },
    )
    .into_iter()
    .map(|(name, value)| serde_json::json!({ "name": name, "value": value }))
    .collect();

    let worker_uid = rustix::process::geteuid().as_raw();
    if worker_uid != uid && worker_uid != 0 {
        env_entries.push(serde_json::json!({
            "name": crate::spec::ENV_KEY_WORKER_UID,
            "value": worker_uid.to_string(),
        }));
    }

    let mut container = serde_json::Map::new();
    container.insert("name".to_owned(), serde_json::json!(RUNNER_CONTAINER_NAME));
    container.insert("image".to_owned(), serde_json::json!(spec.image));
    container
        .insert("imagePullPolicy".to_owned(), serde_json::json!(config.image_pull_policy.as_str()));
    if !spec.command.is_empty() {
        container.insert("command".to_owned(), serde_json::json!(spec.command));
    }
    if !spec.args.is_empty() {
        container.insert("args".to_owned(), serde_json::json!(spec.args));
    }
    container.insert("env".to_owned(), serde_json::Value::Array(env_entries));
    container.insert(
        "securityContext".to_owned(),
        serde_json::json!({
            "runAsNonRoot": true,
            "runAsUser": uid,
            "runAsGroup": gid,
            "allowPrivilegeEscalation": false,
            "readOnlyRootFilesystem": true,
            "capabilities": {
                "drop": ["ALL"],
            },
            "seccompProfile": {
                "type": "RuntimeDefault",
            },
        }),
    );
    let ephemeral_storage = format!("{}Mi", DEFAULT_EPHEMERAL_STORAGE_MIB.get());
    container.insert(
        "resources".to_owned(),
        serde_json::json!({
            "requests": {
                "cpu": cpu,
                "memory": memory,
                "ephemeral-storage": ephemeral_storage,
            },
            "limits": {
                "cpu": cpu,
                "memory": memory,
                "ephemeral-storage": ephemeral_storage,
            },
        }),
    );
    container.insert(
        "volumeMounts".to_owned(),
        serde_json::json!([
            {
                "name": "data",
                "mountPath": data_mount,
            },
            {
                "name": "tmp",
                "mountPath": "/tmp",
            },
        ]),
    );

    let image_pull_secrets: Vec<serde_json::Value> =
        config.image_pull_secrets.iter().map(|name| serde_json::json!({ "name": name })).collect();
    assert!(image_pull_secrets.len() <= IMAGE_PULL_SECRETS_MAX);

    let mut manifest = serde_json::json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {
            "name": handle.as_str(),
            "namespace": config.namespace,
            "labels": labels,
            "annotations": {
                COMMIT_REF_ANNOTATION: spec.commit_ref,
                "ignore-check.kube-linter.io/no-readiness-probe":
                    "batch Job: no serving surface",
                "ignore-check.kube-linter.io/no-liveness-probe":
                    "batch Job: a probe restart would abandon a run",
            },
        },
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": i64::from(active_deadline.get()),
            "ttlSecondsAfterFinished": ttl_seconds,
            "template": {
                "metadata": {
                    "labels": labels,
                },
                "spec": {
                    "restartPolicy": "Never",
                    "terminationGracePeriodSeconds": DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS,
                    "hostNetwork": false,
                    "hostPID": false,
                    "hostIPC": false,
                    "automountServiceAccountToken": false,
                    "enableServiceLinks": false,
                    "nodeSelector": {
                        "kubernetes.io/hostname": config.node_name,
                    },
                    "securityContext": {
                        "runAsNonRoot": true,
                        "runAsUser": uid,
                        "runAsGroup": gid,
                        "seccompProfile": {
                            "type": "RuntimeDefault",
                        },
                    },
                    "imagePullSecrets": image_pull_secrets,
                    "containers": [serde_json::Value::Object(container)],
                    "volumes": [
                        {
                            "name": "data",
                            "persistentVolumeClaim": {
                                "claimName": config.pvc_name,
                            },
                        },
                        {
                            "name": "tmp",
                            "emptyDir": {
                                "medium": "Memory",
                                "sizeLimit": format!("{tmp_limit}Mi"),
                            },
                        },
                    ],
                },
            },
        },
    });
    if let Some(name) = &config.priority_class_name {
        manifest["spec"]["template"]["spec"]["priorityClassName"] = serde_json::json!(name);
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    fn sample_spec() -> crate::spec::RunSpec {
        let mut env = std::collections::BTreeMap::new();
        env.insert("RUST_BACKTRACE".to_owned(), "1".to_owned());
        crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
            project_slug: "elo".to_owned(),
            target_name: "cbor_reader".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
            command: vec!["/usr/local/bin/fuzz".to_owned()],
            args: vec!["--max-total-time=3600".to_owned()],
            env,
            commit_ref: "deadbeef".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(2_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(3_072).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(14_400).unwrap(),
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        }
    }

    #[test]
    fn manifest_enforces_every_hardened_security_and_schema_invariant() {
        let spec = sample_spec();
        let config = crate::k8s_manifest::K8sRunnerConfig::default();

        let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();

        assert_eq!(manifest["apiVersion"], "batch/v1");
        assert_eq!(manifest["kind"], "Job");
        assert_eq!(manifest["metadata"]["name"], "garimpo-0193a1b2c3d4700080000123456789ab");
        assert_eq!(manifest["metadata"]["namespace"], "default");

        let labels = &manifest["metadata"]["labels"];
        assert_eq!(labels["app"], "garimpo-job");
        assert_eq!(labels["app.kubernetes.io/managed-by"], "garimpo");
        assert_eq!(labels["garimpo.io/run-id"], spec.run_id.to_string());
        assert_eq!(labels["garimpo.io/project"], "elo");
        assert_eq!(labels["garimpo.io/target"], "cbor_reader");
        assert_eq!(labels["garimpo.io/kind"], "fuzz");
        assert_eq!(manifest["metadata"]["annotations"]["garimpo.io/commit-ref"], "deadbeef");

        let job_spec = &manifest["spec"];
        assert_eq!(job_spec["backoffLimit"], 0);
        assert_eq!(
            job_spec["activeDeadlineSeconds"],
            14_400 + crate::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS,
        );
        assert_eq!(job_spec["ttlSecondsAfterFinished"], 3_600);
        assert_eq!(job_spec["template"]["metadata"]["labels"], *labels);

        let pod_spec = &job_spec["template"]["spec"];
        assert_eq!(pod_spec["restartPolicy"], "Never");
        assert_eq!(pod_spec["automountServiceAccountToken"], false);
        assert_eq!(pod_spec["enableServiceLinks"], false);
        assert_eq!(pod_spec["nodeSelector"]["kubernetes.io/hostname"], "homelab-2");
        assert_eq!(pod_spec["imagePullSecrets"], serde_json::json!([]));

        let pod_security = &pod_spec["securityContext"];
        assert_eq!(pod_security["runAsNonRoot"], true);
        assert_eq!(pod_security["runAsUser"], 65_532);
        assert_eq!(pod_security["runAsGroup"], 65_532);
        assert_eq!(pod_security["seccompProfile"]["type"], "RuntimeDefault");

        let containers = pod_spec["containers"].as_array().unwrap();
        assert_eq!(containers.len(), 1);
        let container = &containers[0];
        assert_eq!(container["name"], "runner");
        assert_eq!(container["image"], "ghcr.io/lorenzolfm/elo-fuzz:main");
        assert_eq!(container["imagePullPolicy"], "Always");
        assert_eq!(container["command"], serde_json::json!(["/usr/local/bin/fuzz"]));
        assert_eq!(container["args"], serde_json::json!(["--max-total-time=3600"]));

        let worker_uid = rustix::process::geteuid().as_raw();
        let reader = container["env"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "GARIMPO_WORKER_UID");
        if worker_uid == 0 || worker_uid == 65_532 {
            assert!(reader.is_none());
        } else {
            assert_eq!(reader.unwrap()["value"], worker_uid.to_string());
        }

        let container_security = &container["securityContext"];
        assert_eq!(container_security["runAsNonRoot"], true);
        assert_eq!(container_security["runAsUser"], 65_532);
        assert_eq!(container_security["runAsGroup"], 65_532);
        assert_eq!(container_security["allowPrivilegeEscalation"], false);
        assert_eq!(container_security["readOnlyRootFilesystem"], true);
        assert_eq!(container_security["capabilities"]["drop"], serde_json::json!(["ALL"]));
        assert_eq!(container_security["seccompProfile"]["type"], "RuntimeDefault");

        let resources = &container["resources"];
        assert_eq!(resources["requests"]["cpu"], "2000m");
        assert_eq!(resources["limits"]["cpu"], "2000m");
        assert_eq!(resources["requests"]["memory"], "3072Mi");
        assert_eq!(resources["limits"]["memory"], "3072Mi");
        assert_eq!(resources["requests"]["memory"], resources["limits"]["memory"]);

        let mounts = container["volumeMounts"].as_array().unwrap();
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0]["name"], "data");
        assert_eq!(mounts[0]["mountPath"], "/data");
        assert_eq!(mounts[1]["name"], "tmp");
        assert_eq!(mounts[1]["mountPath"], "/tmp");

        let volumes = pod_spec["volumes"].as_array().unwrap();
        assert_eq!(volumes.len(), 2);
        assert_eq!(volumes[0]["name"], "data");
        assert_eq!(volumes[0]["persistentVolumeClaim"]["claimName"], "garimpo-data");
        assert_eq!(volumes[1]["name"], "tmp");
        assert_eq!(volumes[1]["emptyDir"]["medium"], "Memory");
        assert_eq!(volumes[1]["emptyDir"]["sizeLimit"], "256Mi");
    }

    #[test]
    fn config_deserialization_rejects_root_uid_gid_and_zero_tmp_limit() {
        let base = serde_json::to_value(crate::k8s_manifest::K8sRunnerConfig::default()).unwrap();
        for field in ["run_as_user", "run_as_group", "tmp_size_limit_mib"] {
            let mut value = base.clone();
            value[field] = serde_json::json!(0);
            assert!(
                serde_json::from_value::<crate::k8s_manifest::K8sRunnerConfig>(value).is_err(),
                "expected zero {field} to fail deserialization",
            );
        }
    }

    #[test]
    fn manifest_omits_command_and_args_when_empty() {
        let mut spec = sample_spec();
        spec.command.clear();
        spec.args.clear();
        let config = crate::k8s_manifest::K8sRunnerConfig::default();
        let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();
        let container = manifest["spec"]["template"]["spec"]["containers"][0].as_object().unwrap();
        assert!(!container.contains_key("command"));
        assert!(!container.contains_key("args"));
    }

    #[test]
    fn sanitize_label_value_produces_valid_kubernetes_labels() {
        assert_eq!(crate::k8s_manifest::sanitize_label_value("elo"), "elo");
        assert_eq!(crate::k8s_manifest::sanitize_label_value("foo/bar:baz"), "foo-bar-baz");
        assert_eq!(crate::k8s_manifest::sanitize_label_value("---"), "unknown");
        let long = format!("{}-end", "a".repeat(80));
        let sanitized = crate::k8s_manifest::sanitize_label_value(&long);
        assert!(sanitized.len() <= 63);
        assert!(sanitized.chars().next().unwrap().is_ascii_alphanumeric());
        assert!(sanitized.chars().last().unwrap().is_ascii_alphanumeric());
    }

    #[test]
    fn priority_class_uses_the_kubernetes_subdomain_limit_for_the_whole_name() {
        let mut config = serde_json::to_value(crate::K8sRunnerConfig::default()).unwrap();
        assert!(config.get("priority_class_name").is_none());
        let name = "a".repeat(253);
        config["priority_class_name"] = serde_json::json!(name);
        let parsed: crate::K8sRunnerConfig = serde_json::from_value(config.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), config);
        for invalid in ["batch-".to_owned(), "a".repeat(254)] {
            config["priority_class_name"] = serde_json::json!(invalid);
            assert!(serde_json::from_value::<crate::K8sRunnerConfig>(config.clone()).is_err());
        }
    }

    #[test]
    fn priority_class_is_optional_for_both_kinds_of_batch_pod() {
        for kind in [crate::spec::RunKind::Fuzz, crate::spec::RunKind::Mutation] {
            let mut spec = sample_spec();
            spec.kind = kind;
            let mut config = crate::k8s_manifest::K8sRunnerConfig::default();
            let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();
            assert!(manifest["spec"]["template"]["spec"].get("priorityClassName").is_none());

            config.priority_class_name = Some("batch.low".to_owned().try_into().unwrap());
            let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();
            assert_eq!(manifest["spec"]["template"]["spec"]["priorityClassName"], "batch.low");
        }
    }

    #[test]
    fn manifest_lets_job_pods_pull_private_images_through_named_secrets() {
        let config = crate::k8s_manifest::K8sRunnerConfig {
            image_pull_secrets: vec!["ghcr-pull".to_owned(), "mirror.pull".to_owned()],
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        let manifest = crate::k8s_manifest::build_job_manifest(&sample_spec(), &config).unwrap();
        assert_eq!(
            manifest["spec"]["template"]["spec"]["imagePullSecrets"],
            serde_json::json!([{ "name": "ghcr-pull" }, { "name": "mirror.pull" }]),
        );

        let too_many = crate::k8s_manifest::K8sRunnerConfig {
            image_pull_secrets: (0..=crate::k8s_manifest::IMAGE_PULL_SECRETS_MAX)
                .map(|index| format!("pull-{index}"))
                .collect(),
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        for rejected in [
            vec!["Bad_Secret".to_owned()],
            vec![String::new()],
            vec!["ghcr-pull".to_owned(), "ghcr-pull".to_owned()],
        ]
        .into_iter()
        .map(|image_pull_secrets| crate::k8s_manifest::K8sRunnerConfig {
            image_pull_secrets,
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        })
        .chain([too_many])
        {
            assert!(matches!(
                rejected.validate(),
                Err(crate::error::RunnerError::InvalidConfig { field: "image_pull_secrets", .. }),
            ));
        }

        let legacy = serde_json::to_value(crate::k8s_manifest::K8sRunnerConfig::default())
            .unwrap()
            .as_object()
            .unwrap()
            .iter()
            .filter(|(key, _)| key.as_str() != "image_pull_secrets")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<serde_json::Map<_, _>>();
        let parsed: crate::k8s_manifest::K8sRunnerConfig =
            serde_json::from_value(serde_json::Value::Object(legacy)).unwrap();
        assert_eq!(parsed, crate::k8s_manifest::K8sRunnerConfig::default());
    }

    #[test]
    fn config_and_spec_validation_reject_unsafe_inputs() {
        let config = crate::k8s_manifest::K8sRunnerConfig::default();
        let budget = config.budget;

        let mut bad_image = sample_spec();
        bad_image.image = "ghcr.io/bad image".to_owned();
        assert!(crate::k8s_manifest::build_job_manifest(&bad_image, &config).is_err());

        let mut over_mem = sample_spec();
        over_mem.memory_mib = std::num::NonZeroU32::new(budget.max_memory_mib.get() + 1).unwrap();
        assert!(crate::k8s_manifest::build_job_manifest(&over_mem, &config).is_err());

        for bad_path in ["/", "/tmp", "/tmp/nested", "/data/../etc"] {
            let mut bad_mount = sample_spec();
            bad_mount.data_mount_path = bad_path.to_owned();
            assert!(
                crate::k8s_manifest::build_job_manifest(&bad_mount, &config).is_err(),
                "{bad_path}",
            );
        }

        for reserved in
            ["GARIMPO_WORKER_UID", "GARIMPO_RUN_ID", "GARIMPO_DATA_DIR", "TMPDIR", "HOME"]
        {
            let mut bad_env = sample_spec();
            bad_env.env.insert(reserved.to_owned(), "override".to_owned());
            assert!(
                crate::k8s_manifest::build_job_manifest(&bad_env, &config).is_err(),
                "{reserved}",
            );
        }

        let bad_ns = crate::k8s_manifest::K8sRunnerConfig {
            namespace: "Bad_Namespace".to_owned(),
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(bad_ns.validate().is_err());

        let max_ttl = crate::k8s_manifest::K8sRunnerConfig {
            ttl_seconds_after_finished: crate::k8s_manifest::TTL_SECONDS_AFTER_FINISHED_MAX,
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(max_ttl.validate().is_ok());

        let bad_ttl = crate::k8s_manifest::K8sRunnerConfig {
            ttl_seconds_after_finished: crate::k8s_manifest::TTL_SECONDS_AFTER_FINISHED_MAX + 1,
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(bad_ttl.validate().is_err());

        let max_budget_deadline = crate::k8s_manifest::K8sRunnerConfig {
            budget: crate::spec::ResourceBudget {
                max_deadline_seconds: std::num::NonZeroU32::new(
                    crate::k8s_manifest::ACTIVE_DEADLINE_SECONDS_MAX,
                )
                .unwrap(),
                ..crate::spec::ResourceBudget::default()
            },
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(max_budget_deadline.validate().is_ok());

        let bad_budget_deadline = crate::k8s_manifest::K8sRunnerConfig {
            budget: crate::spec::ResourceBudget {
                max_deadline_seconds: std::num::NonZeroU32::new(
                    crate::k8s_manifest::ACTIVE_DEADLINE_SECONDS_MAX + 1,
                )
                .unwrap(),
                ..crate::spec::ResourceBudget::default()
            },
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(matches!(
            bad_budget_deadline.validate(),
            Err(crate::error::RunnerError::InvalidConfig {
                field: "budget.max_deadline_seconds",
                ..
            }),
        ));
        let mut over_cap_spec = sample_spec();
        over_cap_spec.deadline_seconds =
            std::num::NonZeroU32::new(crate::k8s_manifest::ACTIVE_DEADLINE_SECONDS_MAX + 1)
                .unwrap();
        assert!(matches!(
            crate::k8s_manifest::build_job_manifest(&over_cap_spec, &bad_budget_deadline),
            Err(crate::error::RunnerError::InvalidConfig {
                field: "budget.max_deadline_seconds",
                ..
            }),
        ));
    }

    #[test]
    fn canonical_job_labels_preserves_order_and_sanitizes_values() {
        let mut spec = sample_spec();
        spec.project_slug = "foo/bar:baz".to_owned();
        spec.target_name = "---".to_owned();
        let labels = crate::k8s_manifest::canonical_job_labels(&spec);
        assert_eq!(
            labels,
            [
                (crate::k8s_manifest::APP_LABEL, crate::k8s_manifest::APP_JOB_VALUE.to_owned()),
                (
                    crate::k8s_manifest::MANAGED_BY_LABEL,
                    crate::k8s_manifest::MANAGED_BY_VALUE.to_owned(),
                ),
                (crate::k8s_manifest::RUN_ID_LABEL, spec.run_id.to_string()),
                (crate::k8s_manifest::PROJECT_LABEL, "foo-bar-baz".to_owned()),
                (crate::k8s_manifest::TARGET_LABEL, "unknown".to_owned()),
                (crate::k8s_manifest::KIND_LABEL, "fuzz".to_owned()),
            ],
        );
    }

    #[test]
    fn active_deadline_seconds_includes_grace_buffer_and_caps_at_one_day() {
        let config = crate::k8s_manifest::K8sRunnerConfig::default();
        let grace = crate::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS;
        let cap = crate::k8s_manifest::ACTIVE_DEADLINE_SECONDS_MAX;
        assert_eq!(cap, 86_400);

        for (budget_seconds, expected_active) in [
            (1, 1 + grace),
            (300, 300 + grace),
            (1_800, 1_800 + grace),
            (cap - grace, cap),
            (cap - grace + 1, cap),
            (cap - 1, cap),
            (cap, cap),
        ] {
            let mut spec = sample_spec();
            spec.deadline_seconds = std::num::NonZeroU32::new(budget_seconds).unwrap();
            assert_eq!(
                crate::k8s_manifest::active_deadline_seconds(spec.deadline_seconds).get(),
                expected_active,
                "budget_seconds={budget_seconds}",
            );

            let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();
            let active = manifest["spec"]["activeDeadlineSeconds"].as_u64().unwrap();
            assert_eq!(active, u64::from(expected_active), "budget_seconds={budget_seconds}");
            assert!(active <= u64::from(cap));

            let expected_budget = budget_seconds.to_string();
            let env =
                manifest["spec"]["template"]["spec"]["containers"][0]["env"].as_array().unwrap();
            assert!(env.iter().any(|entry| {
                entry["name"] == "GARIMPO_TIME_BUDGET_SECONDS"
                    && entry["value"].as_str() == Some(expected_budget.as_str())
            }));
        }
    }

    #[test]
    #[should_panic(expected = "ACTIVE_DEADLINE_SECONDS_MAX")]
    fn active_deadline_seconds_rejects_budget_above_one_day_cap() {
        let over_cap =
            std::num::NonZeroU32::new(crate::k8s_manifest::ACTIVE_DEADLINE_SECONDS_MAX + 1)
                .unwrap();
        let _ = crate::k8s_manifest::active_deadline_seconds(over_cap);
    }
}
