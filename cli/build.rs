const PROTO_ROOT: &str = "../proto";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    println!("cargo::rerun-if-env-changed=CARGO_FEATURE_TESTING");
    #[expect(
        clippy::disallowed_methods,
        reason = "build script checks CARGO_FEATURE_TESTING to emit test server stubs"
    )]
    let build_server = std::env::var_os("CARGO_FEATURE_TESTING").is_some();
    proto_build::Package::GarimpoV1.compile(
        PROTO_ROOT,
        proto_build::CompileOptions {
            build_client: true,
            build_server,
            file_descriptor_set_path: None,
        },
    )?;
    Ok(())
}
