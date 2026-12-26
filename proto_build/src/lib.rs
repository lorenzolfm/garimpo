use prost::Message as _;

pub const GARIMPO_PACKAGE: &str = "garimpo.v1";

pub const GARIMPO_V1_FILES: &[&str] = &[
    "garimpo/v1/garimpo.proto",
    "garimpo/v1/control.proto",
    "garimpo/v1/types.proto",
    "garimpo/v1/worker.proto",
    "garimpo/v1/projects.proto",
    "garimpo/v1/runs.proto",
    "garimpo/v1/schedules.proto",
    "garimpo/v1/sentinel.proto",
    "garimpo/v1/data_sources.proto",
    "garimpo/v1/observability.proto",
    "garimpo/v1/analyses.proto",
    "garimpo/v1/loops.proto",
    "garimpo/v1/machine_cache.proto",
];

pub const GARIMPO_V1_SKIP_DEBUG: &[&str] = &[
    ".garimpo.v1.CreatePairingTokenResponse",
    ".garimpo.v1.PairRequest",
    ".garimpo.v1.PairResponse",
    ".garimpo.v1.UpsertProjectSecretRequest",
    ".garimpo.v1.SaveProjectSecretRequest",
    ".garimpo.v1.TelegramChannelTargetInput",
    ".garimpo.v1.WebhookChannelTargetInput",
    ".garimpo.v1.CreateNotifyChannelRequest",
    ".garimpo.v1.UpdateNotifyChannelRequest",
    ".garimpo.v1.ResolvedSecret",
    ".garimpo.v1.LeasedJobAssignment",
    ".garimpo.v1.LeaseJobResponse",
    ".garimpo.v1.GetPrepareResponse",
    ".garimpo.v1.ConnectRequest",
    ".garimpo.v1.DataSourcesServiceUpdateRequest",
    ".garimpo.v1.AnalystServicePairRequest",
    ".garimpo.v1.AnalystServicePairResponse",
    ".garimpo.v1.AnalystServiceLeaseResponse",
    ".garimpo.v1.AnalysisAssignment",
];

pub const ADMIN_PACKAGE: &str = "garimpo.admin.v1";

pub const ADMIN_SERVICE: &str = "AdminService";

pub const ADMIN_V1_FILES: &[&str] = &["garimpo/admin/v1/admin.proto"];

pub const ADMIN_V1_SKIP_DEBUG: &[&str] = &["."];

pub const PROTO_ENTRIES_MAX: usize = 64;

pub const ADMIN_MESSAGES_MAX: usize = 128;

pub const ADMIN_RPCS_MAX: usize = 128;

const fn bytes_start_with(haystack: &[u8], prefix: &[u8]) -> bool {
    if haystack.len() < prefix.len() {
        return false;
    }
    let mut index = 0;
    while index < prefix.len() {
        if haystack[index] != prefix[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn bytes_end_with(haystack: &[u8], suffix: &[u8]) -> bool {
    if haystack.len() < suffix.len() {
        return false;
    }
    let offset = haystack.len() - suffix.len();
    let mut index = 0;
    while index < suffix.len() {
        if haystack[offset + index] != suffix[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn assert_proto_manifest(files: &[&str]) {
    assert!(!files.is_empty(), "proto manifest must not be empty");
    let mut index = 0;
    while index < files.len() {
        let bytes = files[index].as_bytes();
        assert!(!bytes.is_empty(), "proto manifest entry must not be empty");
        assert!(bytes[0] != b'/', "proto manifest entry must be relative");
        assert!(bytes_end_with(bytes, b".proto"), "proto manifest entry must end with .proto");
        index += 1;
    }
}

const _: () = {
    assert_proto_manifest(GARIMPO_V1_FILES);
    assert_proto_manifest(ADMIN_V1_FILES);
    assert!(
        GARIMPO_V1_FILES.len() + ADMIN_V1_FILES.len() <= PROTO_ENTRIES_MAX,
        "proto manifest exceeds PROTO_ENTRIES_MAX",
    );
    assert!(!GARIMPO_V1_SKIP_DEBUG.is_empty(), "GARIMPO_V1_SKIP_DEBUG must not be empty");
    assert!(!ADMIN_V1_SKIP_DEBUG.is_empty(), "ADMIN_V1_SKIP_DEBUG must not be empty");
    let mut index = 0;
    while index < GARIMPO_V1_SKIP_DEBUG.len() {
        assert!(
            bytes_start_with(GARIMPO_V1_SKIP_DEBUG[index].as_bytes(), b".garimpo.v1."),
            "GARIMPO_V1_SKIP_DEBUG entry must target .garimpo.v1.",
        );
        index += 1;
    }
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    GarimpoV1,
    AdminV1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompileOptions<'path> {
    pub build_client: bool,
    pub build_server: bool,
    pub file_descriptor_set_path: Option<&'path std::path::Path>,
}

impl Package {
    pub const ALL: [Self; 2] = [Self::GarimpoV1, Self::AdminV1];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::GarimpoV1 => GARIMPO_PACKAGE,
            Self::AdminV1 => ADMIN_PACKAGE,
        }
    }

    #[must_use]
    pub const fn files(self) -> &'static [&'static str] {
        match self {
            Self::GarimpoV1 => GARIMPO_V1_FILES,
            Self::AdminV1 => ADMIN_V1_FILES,
        }
    }

    #[must_use]
    pub const fn skip_debug(self) -> &'static [&'static str] {
        match self {
            Self::GarimpoV1 => GARIMPO_V1_SKIP_DEBUG,
            Self::AdminV1 => ADMIN_V1_SKIP_DEBUG,
        }
    }

    pub fn compile(self, proto_root: &str, options: CompileOptions<'_>) -> std::io::Result<()> {
        assert!(!proto_root.is_empty(), "proto_root must not be empty");
        assert!(
            options.build_client
                || options.build_server
                || options.file_descriptor_set_path.is_some(),
            "proto compilation must emit client, server, or a file descriptor set",
        );
        let files = resolve_files(proto_root, self.files());
        let mut config = prost_build::Config::new();
        config.type_attribute(".", "#[allow(clippy::all)]");
        config.skip_debug(self.skip_debug());
        if let Some(path) = options.file_descriptor_set_path {
            assert!(!path.as_os_str().is_empty(), "file_descriptor_set_path must not be empty");
            config.file_descriptor_set_path(path);
        }
        if options.build_client || options.build_server {
            config.service_generator(Box::new(Services::new(options)));
        }
        config.compile_protos(&files, &[std::path::PathBuf::from(proto_root)])
    }
}

const TRANSPORT_CONSTRUCTOR: &str = "connect";

struct Services {
    connecting: Box<dyn prost_build::ServiceGenerator>,
    plain: Box<dyn prost_build::ServiceGenerator>,
}

impl Services {
    fn new(options: CompileOptions<'_>) -> Self {
        let generator = |transport| {
            tonic_prost_build::configure()
                .build_client(options.build_client)
                .build_server(options.build_server)
                .build_transport(transport)
                .service_generator()
        };
        Self { connecting: generator(true), plain: generator(false) }
    }
}

impl prost_build::ServiceGenerator for Services {
    fn generate(&mut self, service: prost_build::Service, buffer: &mut String) {
        let taken = service.methods.iter().any(|method| method.name == TRANSPORT_CONSTRUCTOR);
        let generator = if taken { &mut self.plain } else { &mut self.connecting };
        generator.generate(service, buffer);
    }

    fn finalize(&mut self, buffer: &mut String) {
        self.connecting.finalize(buffer);
        self.plain.finalize(buffer);
    }
}

fn is_clean_relative_path(path: &std::path::Path) -> bool {
    let mut components = path.components();
    let Some(first) = components.next() else {
        return false;
    };
    if !matches!(first, std::path::Component::Normal(_)) {
        return false;
    }
    components.all(|component| matches!(component, std::path::Component::Normal(_)))
}

#[must_use]
pub fn resolve_files(proto_root: &str, files: &[&str]) -> Vec<std::path::PathBuf> {
    assert!(!proto_root.is_empty(), "proto_root must not be empty");
    assert!(files.len() <= PROTO_ENTRIES_MAX, "file list exceeds PROTO_ENTRIES_MAX");
    let root = std::path::Path::new(proto_root);
    let mut resolved = Vec::with_capacity(files.len());
    for &file in files {
        let relative = std::path::Path::new(file);
        assert!(
            is_clean_relative_path(relative),
            "proto file path must be a clean relative path: {file}",
        );
        resolved.push(root.join(relative));
    }
    assert_eq!(resolved.len(), files.len());
    resolved
}

pub fn verify_packages(
    proto_root: &str,
    packages: &[Package],
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(!packages.is_empty(), "packages must not be empty");
    assert!(packages.len() <= PROTO_ENTRIES_MAX, "packages exceeds PROTO_ENTRIES_MAX");
    let mut listed = Vec::new();
    for &package in packages {
        listed.extend_from_slice(package.files());
    }
    verify_proto_dir(proto_root, &listed)
}

pub fn verify_proto_dir(
    proto_root: &str,
    files: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(!proto_root.is_empty(), "proto_root must not be empty");
    if files.len() > PROTO_ENTRIES_MAX {
        return Err(format!("listed more than {PROTO_ENTRIES_MAX} proto files").into());
    }
    let mut listed = std::collections::BTreeSet::new();
    let mut duplicates = Vec::new();
    for &file in files {
        let relative = std::path::Path::new(file);
        if !is_clean_relative_path(relative) {
            return Err(format!("proto file path must be a clean relative path: {file}").into());
        }
        if !listed.insert(relative.to_path_buf()) {
            duplicates.push(file);
        }
    }
    if !duplicates.is_empty() {
        return Err(format!("duplicate proto files listed: {duplicates:?}").into());
    }

    let root = std::path::Path::new(proto_root);
    let mut found = std::collections::BTreeSet::new();
    let mut directories = vec![root.to_path_buf()];
    let mut entries_visited: usize = 0;
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory)? {
            entries_visited += 1;
            if entries_visited > PROTO_ENTRIES_MAX {
                return Err(
                    format!("{proto_root} holds more than {PROTO_ENTRIES_MAX} entries").into()
                );
            }
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_symlink() {
                return Err(format!("{proto_root} contains a symlink: {}", path.display()).into());
            }
            if file_type.is_dir() {
                directories.push(path);
            } else if file_type.is_file() {
                if path.extension().is_some_and(|extension| extension == "proto") {
                    let relative = path
                        .strip_prefix(root)
                        .map_err(|error| format!("{}: {error}", path.display()))?
                        .to_path_buf();
                    let inserted = found.insert(relative);
                    assert!(inserted, "filesystem yielded duplicate path in directory walk");
                }
            } else {
                return Err(format!(
                    "{proto_root} contains a non-regular entry: {}",
                    path.display()
                )
                .into());
            }
        }
    }
    assert!(entries_visited <= PROTO_ENTRIES_MAX);
    if found != listed {
        let unlisted: Vec<String> =
            found.difference(&listed).map(|path| path.display().to_string()).collect();
        let missing: Vec<String> =
            listed.difference(&found).map(|path| path.display().to_string()).collect();
        return Err(format!(
            "proto manifest must match {proto_root}: \
             unlisted {unlisted:?}, listed but missing {missing:?}"
        )
        .into());
    }
    assert_eq!(found.len(), listed.len());
    Ok(())
}

#[derive(Debug, Clone)]
pub struct AdminServiceDescriptor {
    service: prost_types::ServiceDescriptorProto,
    messages: std::collections::BTreeMap<String, prost_types::DescriptorProto>,
}

impl AdminServiceDescriptor {
    #[must_use]
    pub const fn service(&self) -> &prost_types::ServiceDescriptorProto {
        &self.service
    }

    #[must_use]
    pub fn methods(&self) -> &[prost_types::MethodDescriptorProto] {
        assert!(
            !self.service.method.is_empty(),
            "AdminServiceDescriptor must have at least one RPC"
        );
        &self.service.method
    }

    #[must_use]
    pub fn message(&self, name: &str) -> Option<&prost_types::DescriptorProto> {
        assert!(!name.is_empty(), "message name must not be empty");
        self.messages.get(name)
    }

    #[must_use]
    pub fn rpc_names(&self) -> Vec<&str> {
        let names: Vec<&str> =
            self.methods().iter().map(prost_types::MethodDescriptorProto::name).collect();
        assert!(!names.is_empty(), "AdminServiceDescriptor must yield at least one RPC name");
        names
    }
}

pub fn load_admin_service(
    descriptors: &[u8],
) -> Result<AdminServiceDescriptor, Box<dyn std::error::Error>> {
    let set = prost_types::FileDescriptorSet::decode(descriptors)?;
    if set.file.len() > PROTO_ENTRIES_MAX {
        return Err(format!("descriptor set holds more than {PROTO_ENTRIES_MAX} files").into());
    }
    let mut messages = std::collections::BTreeMap::new();
    let mut admin_service = None;
    let mut admin_service_count: usize = 0;
    for file in set.file.into_iter().filter(|file| file.package() == ADMIN_PACKAGE) {
        for message in file.message_type {
            if messages.len() >= ADMIN_MESSAGES_MAX {
                return Err(format!(
                    "{ADMIN_PACKAGE} holds more than {ADMIN_MESSAGES_MAX} messages"
                )
                .into());
            }
            let name = message.name();
            if name.is_empty() {
                return Err(format!("{ADMIN_PACKAGE} has a message with an empty name").into());
            }
            match messages.entry(name.to_owned()) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(message);
                },
                std::collections::btree_map::Entry::Occupied(entry) => {
                    return Err(format!("{ADMIN_PACKAGE}.{}: described twice", entry.key()).into());
                },
            }
        }
        if file.service.len() > ADMIN_RPCS_MAX {
            return Err(format!("{ADMIN_PACKAGE} holds more than {ADMIN_RPCS_MAX} services").into());
        }
        for service in file.service.into_iter().filter(|service| service.name() == ADMIN_SERVICE) {
            if admin_service_count == 0 {
                admin_service = Some(service);
            }
            admin_service_count += 1;
        }
    }
    let Some(service) = admin_service.filter(|_| admin_service_count == 1) else {
        return Err(format!(
            "{admin_service_count} services named {ADMIN_PACKAGE}.{ADMIN_SERVICE}"
        )
        .into());
    };
    if service.method.is_empty() {
        return Err(format!("{ADMIN_PACKAGE}.{ADMIN_SERVICE} has no RPC").into());
    }
    if service.method.len() > ADMIN_RPCS_MAX {
        return Err(
            format!("{ADMIN_PACKAGE}.{ADMIN_SERVICE} has more than {ADMIN_RPCS_MAX} RPCs").into()
        );
    }
    let mut seen_methods = std::collections::BTreeSet::new();
    for method in &service.method {
        let name = method.name();
        if name.is_empty() {
            return Err(
                format!("{ADMIN_PACKAGE}.{ADMIN_SERVICE} has an RPC with an empty name").into()
            );
        }
        if !seen_methods.insert(name) {
            return Err(
                format!("{ADMIN_PACKAGE}.{ADMIN_SERVICE}.{name}: RPC described twice").into()
            );
        }
    }
    assert_eq!(service.name(), ADMIN_SERVICE);
    assert_eq!(seen_methods.len(), service.method.len());
    Ok(AdminServiceDescriptor { service, messages })
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> std::io::Result<Self> {
            let sequence = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("garimpo-proto-build-{}-{sequence}-{name}", std::process::id()));
            if dir.exists() {
                std::fs::remove_dir_all(&dir)?;
            }
            std::fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }

        fn path_string(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn encoded_descriptor_set(files: Vec<prost_types::FileDescriptorProto>) -> Vec<u8> {
        let set = prost_types::FileDescriptorSet { file: files };
        set.encode_to_vec()
    }

    fn admin_service_proto(methods: &[&str]) -> prost_types::ServiceDescriptorProto {
        prost_types::ServiceDescriptorProto {
            name: Some(crate::ADMIN_SERVICE.to_owned()),
            method: methods
                .iter()
                .map(|name| prost_types::MethodDescriptorProto {
                    name: Some((*name).to_owned()),
                    ..prost_types::MethodDescriptorProto::default()
                })
                .collect(),
            ..prost_types::ServiceDescriptorProto::default()
        }
    }

    #[test]
    fn resolve_files_joins_proto_root() {
        let root_paths = crate::resolve_files("proto", crate::ADMIN_V1_FILES);
        assert_eq!(
            root_paths,
            vec![std::path::PathBuf::from("proto/garimpo/admin/v1/admin.proto")]
        );

        let parent_paths = crate::resolve_files("../proto", crate::ADMIN_V1_FILES);
        assert_eq!(
            parent_paths,
            vec![std::path::PathBuf::from("../proto/garimpo/admin/v1/admin.proto")]
        );
    }

    #[test]
    #[should_panic(expected = "clean relative path")]
    fn resolve_files_rejects_parent_traversal() {
        drop(crate::resolve_files("proto", &["../secret.proto"]));
    }

    #[test]
    fn workspace_manifest_matches_proto_dir() {
        let proto_root = concat!(env!("CARGO_MANIFEST_DIR"), "/../proto");
        crate::verify_packages(proto_root, &crate::Package::ALL).unwrap();
    }

    #[test]
    fn skip_debug_contains_all_secret_messages() {
        let expected = [
            ".garimpo.v1.CreatePairingTokenResponse",
            ".garimpo.v1.PairRequest",
            ".garimpo.v1.PairResponse",
            ".garimpo.v1.UpsertProjectSecretRequest",
            ".garimpo.v1.SaveProjectSecretRequest",
            ".garimpo.v1.TelegramChannelTargetInput",
            ".garimpo.v1.WebhookChannelTargetInput",
            ".garimpo.v1.CreateNotifyChannelRequest",
            ".garimpo.v1.UpdateNotifyChannelRequest",
            ".garimpo.v1.ResolvedSecret",
            ".garimpo.v1.LeasedJobAssignment",
            ".garimpo.v1.LeaseJobResponse",
            ".garimpo.v1.GetPrepareResponse",
            ".garimpo.v1.ConnectRequest",
            ".garimpo.v1.DataSourcesServiceUpdateRequest",
            ".garimpo.v1.AnalystServicePairRequest",
            ".garimpo.v1.AnalystServicePairResponse",
            ".garimpo.v1.AnalystServiceLeaseResponse",
            ".garimpo.v1.AnalysisAssignment",
        ];
        assert_eq!(crate::Package::GarimpoV1.skip_debug(), &expected);
        assert_eq!(crate::Package::AdminV1.skip_debug(), &["."]);
    }

    #[test]
    fn verify_proto_dir_detects_unlisted_and_missing_files() {
        let dir = TempDir::new("mismatch").unwrap();
        let nested = dir.path().join("v1");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("a.proto"), "").unwrap();
        std::fs::write(nested.join("extra.proto"), "").unwrap();
        std::fs::write(nested.join("notes.txt"), "").unwrap();
        let root = dir.path_string();

        let err = crate::verify_proto_dir(&root, &["v1/a.proto", "v1/missing.proto"]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("unlisted"), "unexpected error: {msg}");
        assert!(msg.contains("extra.proto"), "unexpected error: {msg}");
        assert!(msg.contains("listed but missing"), "unexpected error: {msg}");
        assert!(msg.contains("missing.proto"), "unexpected error: {msg}");

        crate::verify_proto_dir(&root, &["v1/a.proto", "v1/extra.proto"]).unwrap();
    }

    #[test]
    fn verify_proto_dir_rejects_duplicate_and_non_relative_entries() {
        let dir = TempDir::new("duplicates").unwrap();
        std::fs::write(dir.path().join("a.proto"), "").unwrap();
        let root = dir.path_string();

        let duplicate_err = crate::verify_proto_dir(&root, &["a.proto", "a.proto"]).unwrap_err();
        assert!(
            duplicate_err.to_string().contains("duplicate proto files listed"),
            "unexpected error: {duplicate_err}",
        );

        let traversal_err = crate::verify_proto_dir(&root, &["../a.proto"]).unwrap_err();
        assert!(
            traversal_err.to_string().contains("clean relative path"),
            "unexpected error: {traversal_err}",
        );
    }

    #[test]
    fn verify_proto_dir_enforces_max_entries_limit_including_non_proto_files() {
        let dir = TempDir::new("limit-proto").unwrap();
        for index in 0..=crate::PROTO_ENTRIES_MAX {
            std::fs::write(dir.path().join(format!("f{index}.proto")), "").unwrap();
        }
        let err = crate::verify_proto_dir(&dir.path_string(), &[]).unwrap_err();
        assert!(
            err.to_string()
                .contains(&format!("holds more than {} entries", crate::PROTO_ENTRIES_MAX)),
            "unexpected error: {err}",
        );

        let non_proto_dir = TempDir::new("limit-non-proto").unwrap();
        for index in 0..=crate::PROTO_ENTRIES_MAX {
            std::fs::write(non_proto_dir.path().join(format!("f{index}.txt")), "").unwrap();
        }
        let err = crate::verify_proto_dir(&non_proto_dir.path_string(), &[]).unwrap_err();
        assert!(
            err.to_string()
                .contains(&format!("holds more than {} entries", crate::PROTO_ENTRIES_MAX)),
            "unexpected error: {err}",
        );
    }

    #[cfg(unix)]
    #[test]
    fn verify_proto_dir_rejects_symlinks_without_looping() {
        let dir = TempDir::new("symlink-cycle").unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();

        let err = crate::verify_proto_dir(&dir.path_string(), &[]).unwrap_err();
        assert!(err.to_string().contains("contains a symlink"), "unexpected error: {err}");
    }

    #[test]
    fn load_admin_service_extracts_service_and_messages() {
        let bytes = encoded_descriptor_set(vec![
            prost_types::FileDescriptorProto {
                package: Some("garimpo.v1".to_owned()),
                message_type: vec![prost_types::DescriptorProto {
                    name: Some("Ignored".to_owned()),
                    ..prost_types::DescriptorProto::default()
                }],
                service: vec![admin_service_proto(&["IgnoredRpc"])],
                ..prost_types::FileDescriptorProto::default()
            },
            prost_types::FileDescriptorProto {
                package: Some(crate::ADMIN_PACKAGE.to_owned()),
                message_type: vec![prost_types::DescriptorProto {
                    name: Some("SignInRequest".to_owned()),
                    ..prost_types::DescriptorProto::default()
                }],
                service: vec![admin_service_proto(&["SignIn", "WhoAmI"])],
                ..prost_types::FileDescriptorProto::default()
            },
        ]);

        let loaded = crate::load_admin_service(&bytes).unwrap();
        assert_eq!(loaded.service().name(), crate::ADMIN_SERVICE);
        assert_eq!(loaded.rpc_names(), vec!["SignIn", "WhoAmI"]);
        assert!(loaded.message("SignInRequest").is_some());
        assert!(loaded.message("Ignored").is_none());
    }

    #[test]
    fn load_admin_service_rejects_zero_or_multiple_services() {
        let zero = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&zero).unwrap_err();
        assert!(
            err.to_string().contains("0 services named garimpo.admin.v1.AdminService"),
            "unexpected error: {err}",
        );

        let two = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&["SignIn"]), admin_service_proto(&["SignOut"])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&two).unwrap_err();
        assert!(
            err.to_string().contains("2 services named garimpo.admin.v1.AdminService"),
            "unexpected error: {err}",
        );
    }

    #[test]
    fn load_admin_service_rejects_empty_and_duplicate_rpcs_and_messages() {
        let empty = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&[])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&empty).unwrap_err();
        assert!(
            err.to_string().contains("garimpo.admin.v1.AdminService has no RPC"),
            "unexpected error: {err}",
        );

        let unnamed_rpc = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&[""])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&unnamed_rpc).unwrap_err();
        assert!(err.to_string().contains("RPC with an empty name"), "unexpected error: {err}");

        let duplicate_rpc = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&["SignIn", "SignIn"])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&duplicate_rpc).unwrap_err();
        assert!(err.to_string().contains("RPC described twice"), "unexpected error: {err}");

        let duplicate_message = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            message_type: vec![
                prost_types::DescriptorProto {
                    name: Some("SignInRequest".to_owned()),
                    ..prost_types::DescriptorProto::default()
                },
                prost_types::DescriptorProto {
                    name: Some("SignInRequest".to_owned()),
                    ..prost_types::DescriptorProto::default()
                },
            ],
            service: vec![admin_service_proto(&["SignIn"])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&duplicate_message).unwrap_err();
        assert!(err.to_string().contains("described twice"), "unexpected error: {err}");

        let unnamed_message = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            message_type: vec![prost_types::DescriptorProto {
                name: Some(String::new()),
                ..prost_types::DescriptorProto::default()
            }],
            service: vec![admin_service_proto(&["SignIn"])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&unnamed_message).unwrap_err();
        assert!(err.to_string().contains("message with an empty name"), "unexpected error: {err}");
    }

    #[test]
    fn load_admin_service_rejects_invalid_bytes() {
        let err = crate::load_admin_service(&[0xff, 0xff, 0xff]).unwrap_err();
        assert_ne!(err.to_string(), "");
    }
}
