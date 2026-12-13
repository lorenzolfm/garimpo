fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=../proto/garimpo/v1/garimpo.proto");
    tonic_prost_build::configure()
        .build_server(false)
        .compile_protos(&["../proto/garimpo/v1/garimpo.proto"], &["../proto"])?;
    Ok(())
}
