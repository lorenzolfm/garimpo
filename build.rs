const PROTO_ROOT: &str = "proto";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    proto_build::compile_garimpo_v1(PROTO_ROOT, |builder| builder.build_server(false))?;
    proto_build::compile_admin_v1(PROTO_ROOT, |builder| builder.build_server(false))?;
    Ok(())
}
