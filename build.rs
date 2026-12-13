const PROTO_ROOT: &str = "proto";

const GARIMPO_V1_FILES: &[&str] = &[
    "proto/garimpo/v1/garimpo.proto",
    "proto/garimpo/v1/control.proto",
    "proto/garimpo/v1/types.proto",
    "proto/garimpo/v1/worker.proto",
    "proto/garimpo/v1/projects.proto",
    "proto/garimpo/v1/runs.proto",
];

const GARIMPO_V1_SKIP_DEBUG: &[&str] = &[
    ".garimpo.v1.CreateFleetPairingTokenResponse",
    ".garimpo.v1.CreatePairingTokenResponse",
    ".garimpo.v1.RegisterMachineRequest",
    ".garimpo.v1.RegisterMachineResponse",
    ".garimpo.v1.PairRequest",
    ".garimpo.v1.PairResponse",
    ".garimpo.v1.UpsertProjectSecretRequest",
    ".garimpo.v1.ResolvedSecret",
    ".garimpo.v1.LeasedJobAssignment",
    ".garimpo.v1.LeaseJobResponse",
];

const ADMIN_V1_FILES: &[&str] = &["proto/garimpo/admin/v1/admin.proto"];

const PACKAGES: [(&[&str], &[&str]); 2] =
    [(GARIMPO_V1_FILES, GARIMPO_V1_SKIP_DEBUG), (ADMIN_V1_FILES, &["."])];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    for &(files, skip_debug) in &PACKAGES {
        tonic_prost_build::configure()
            .build_server(false)
            .skip_debug(skip_debug)
            .compile_protos(files, &[PROTO_ROOT])?;
    }
    Ok(())
}
