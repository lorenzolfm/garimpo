const PROTO_ROOT: &str = "proto";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    let options = proto_build::CompileOptions {
        build_client: true,
        build_server: false,
        file_descriptor_set_path: None,
    };
    proto_build::Package::GarimpoV1.compile(PROTO_ROOT, options)?;
    proto_build::Package::AdminV1.compile(PROTO_ROOT, options)?;
    Ok(())
}
