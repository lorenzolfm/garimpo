use prost::Message as _;

pub const GARIMPO_V1_FILES: &[&str] = &[
    "garimpo/v1/garimpo.proto",
    "garimpo/v1/control.proto",
    "garimpo/v1/types.proto",
    "garimpo/v1/worker.proto",
    "garimpo/v1/projects.proto",
    "garimpo/v1/runs.proto",
];

pub const GARIMPO_V1_SKIP_DEBUG: &[&str] = &[
    ".garimpo.v1.CreatePairingTokenResponse",
    ".garimpo.v1.PairRequest",
    ".garimpo.v1.PairResponse",
    ".garimpo.v1.UpsertProjectSecretRequest",
    ".garimpo.v1.ResolvedSecret",
    ".garimpo.v1.LeasedJobAssignment",
    ".garimpo.v1.LeaseJobResponse",
];

pub const ADMIN_V1_FILES: &[&str] = &["garimpo/admin/v1/admin.proto"];

pub const ADMIN_V1_SKIP_DEBUG: &[&str] = &["."];

pub const ADMIN_PACKAGE: &str = "garimpo.admin.v1";

pub const ADMIN_SERVICE: &str = "AdminService";

pub const PROTO_FILES_MAX: usize = 64;

#[must_use]
pub fn resolve_files(proto_root: &str, files: &[&str]) -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(proto_root);
    files.iter().map(|file| root.join(file)).collect()
}

pub fn verify_proto_dir(
    proto_root: &str,
    files: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut found = Vec::new();
    let mut directories = vec![std::path::PathBuf::from(proto_root)];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "proto") {
                found.push(path.to_string_lossy().into_owned());
            }
            if found.len() + directories.len() > PROTO_FILES_MAX {
                return Err(
                    format!("{proto_root} holds more than {PROTO_FILES_MAX} entries").into()
                );
            }
        }
    }
    found.sort();
    let mut listed: Vec<String> = resolve_files(proto_root, files)
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    listed.sort();
    if found != listed {
        let unlisted: Vec<&str> =
            found.iter().filter(|file| !listed.contains(file)).map(String::as_str).collect();
        let missing: Vec<&str> =
            listed.iter().filter(|file| !found.contains(file)).map(String::as_str).collect();
        return Err(format!(
            "build.rs's PACKAGES lists each proto file, so each gets whole requests: \
             unlisted {unlisted:?}, listed but missing {missing:?}"
        )
        .into());
    }
    Ok(())
}

pub fn compile_garimpo_v1(
    proto_root: &str,
    configure: impl FnOnce(tonic_prost_build::Builder) -> tonic_prost_build::Builder,
) -> std::io::Result<()> {
    let files = resolve_files(proto_root, GARIMPO_V1_FILES);
    configure(tonic_prost_build::configure())
        .skip_debug(GARIMPO_V1_SKIP_DEBUG)
        .compile_protos(&files, &[std::path::PathBuf::from(proto_root)])
}

pub fn compile_admin_v1(
    proto_root: &str,
    configure: impl FnOnce(tonic_prost_build::Builder) -> tonic_prost_build::Builder,
) -> std::io::Result<()> {
    let files = resolve_files(proto_root, ADMIN_V1_FILES);
    configure(tonic_prost_build::configure())
        .skip_debug(ADMIN_V1_SKIP_DEBUG)
        .compile_protos(&files, &[std::path::PathBuf::from(proto_root)])
}

#[derive(Debug, Clone)]
pub struct AdminServiceDescriptor {
    pub service: prost_types::ServiceDescriptorProto,
    pub messages: std::collections::BTreeMap<String, prost_types::DescriptorProto>,
}

impl AdminServiceDescriptor {
    #[must_use]
    pub fn rpc_names(&self) -> Vec<&str> {
        self.service.method.iter().map(prost_types::MethodDescriptorProto::name).collect()
    }
}

pub fn load_admin_service(
    descriptors: &[u8],
) -> Result<AdminServiceDescriptor, Box<dyn std::error::Error>> {
    let set = prost_types::FileDescriptorSet::decode(descriptors)?;
    let mut messages = std::collections::BTreeMap::new();
    let mut services = Vec::new();
    for file in set.file.into_iter().filter(|file| file.package() == ADMIN_PACKAGE) {
        for message in file.message_type {
            messages.insert(message.name().to_owned(), message);
        }
        services.extend(file.service.into_iter().filter(|service| service.name() == ADMIN_SERVICE));
    }
    let count = services.len();
    let mut iter = services.into_iter();
    let (Some(service), None) = (iter.next(), iter.next()) else {
        return Err(format!("{count} services named {ADMIN_PACKAGE}.{ADMIN_SERVICE}").into());
    };
    if service.method.is_empty() {
        return Err(format!("{ADMIN_PACKAGE}.{ADMIN_SERVICE} has no RPC").into());
    }
    Ok(AdminServiceDescriptor { service, messages })
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    fn temp_dir(name: &str) -> std::io::Result<std::path::PathBuf> {
        let dir =
            std::env::temp_dir().join(format!("garimpo-proto-build-{}-{name}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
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
    fn workspace_manifest_matches_proto_dir() {
        let proto_root = concat!(env!("CARGO_MANIFEST_DIR"), "/../proto");
        let mut all_files = Vec::new();
        all_files.extend_from_slice(crate::GARIMPO_V1_FILES);
        all_files.extend_from_slice(crate::ADMIN_V1_FILES);
        crate::verify_proto_dir(proto_root, &all_files).unwrap();
    }

    #[test]
    fn skip_debug_contains_all_secret_messages() {
        let expected = [
            ".garimpo.v1.CreatePairingTokenResponse",
            ".garimpo.v1.PairRequest",
            ".garimpo.v1.PairResponse",
            ".garimpo.v1.UpsertProjectSecretRequest",
            ".garimpo.v1.ResolvedSecret",
            ".garimpo.v1.LeasedJobAssignment",
            ".garimpo.v1.LeaseJobResponse",
        ];
        assert_eq!(crate::GARIMPO_V1_SKIP_DEBUG, &expected);
    }

    #[test]
    fn verify_proto_dir_detects_unlisted_and_missing_files() {
        let dir = temp_dir("mismatch").unwrap();
        let nested = dir.join("v1");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("a.proto"), "").unwrap();
        std::fs::write(nested.join("extra.proto"), "").unwrap();
        std::fs::write(nested.join("notes.txt"), "").unwrap();
        let root = dir.to_string_lossy().into_owned();

        let err = crate::verify_proto_dir(&root, &["v1/a.proto", "v1/missing.proto"]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("unlisted"), "unexpected error: {msg}");
        assert!(msg.contains("extra.proto"), "unexpected error: {msg}");
        assert!(msg.contains("listed but missing"), "unexpected error: {msg}");
        assert!(msg.contains("missing.proto"), "unexpected error: {msg}");

        crate::verify_proto_dir(&root, &["v1/a.proto", "v1/extra.proto"]).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verify_proto_dir_enforces_max_entries_limit() {
        let dir = temp_dir("limit").unwrap();
        for index in 0..=crate::PROTO_FILES_MAX {
            std::fs::write(dir.join(format!("f{index}.proto")), "").unwrap();
        }
        let root = dir.to_string_lossy().into_owned();

        let err = crate::verify_proto_dir(&root, &[]).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains(&format!("holds more than {} entries", crate::PROTO_FILES_MAX)),
            "unexpected error: {msg}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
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
        assert_eq!(loaded.service.name(), crate::ADMIN_SERVICE);
        assert_eq!(loaded.rpc_names(), vec!["SignIn", "WhoAmI"]);
        assert!(loaded.messages.contains_key("SignInRequest"));
        assert!(!loaded.messages.contains_key("Ignored"));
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
            "unexpected error: {err}"
        );

        let two = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&["SignIn"]), admin_service_proto(&["SignOut"])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&two).unwrap_err();
        assert!(
            err.to_string().contains("2 services named garimpo.admin.v1.AdminService"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn load_admin_service_rejects_empty_rpc_list() {
        let empty = encoded_descriptor_set(vec![prost_types::FileDescriptorProto {
            package: Some(crate::ADMIN_PACKAGE.to_owned()),
            service: vec![admin_service_proto(&[])],
            ..prost_types::FileDescriptorProto::default()
        }]);
        let err = crate::load_admin_service(&empty).unwrap_err();
        assert!(
            err.to_string().contains("garimpo.admin.v1.AdminService has no RPC"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn load_admin_service_rejects_invalid_bytes() {
        let err = crate::load_admin_service(&[0xff, 0xff, 0xff]).unwrap_err();
        assert_ne!(err.to_string(), "");
    }
}
