const PROTO_ROOT: &str = "../proto";

const GARIMPO_V1_FILES: &[&str] = &[
    "../proto/garimpo/v1/garimpo.proto",
    "../proto/garimpo/v1/control.proto",
    "../proto/garimpo/v1/types.proto",
    "../proto/garimpo/v1/worker.proto",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    tonic_prost_build::configure()
        .build_server(false)
        .compile_protos(GARIMPO_V1_FILES, &[PROTO_ROOT])?;
    Ok(())
}
