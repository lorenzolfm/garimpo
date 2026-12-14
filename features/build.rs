#![expect(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "build script reads proto files and writes generated code to OUT_DIR"
)]

use std::fmt::Write as _;

const PROTO_ROOT: &str = "../proto";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for file in proto_build::resolve_files(PROTO_ROOT, proto_build::ADMIN_V1_FILES) {
        println!("cargo::rerun-if-changed={}", file.display());
    }

    let out_dir = std::env::var("OUT_DIR")?;
    let out_dir = std::path::Path::new(&out_dir);

    let descriptors_path = out_dir.join(format!("{}.bin", proto_build::ADMIN_PACKAGE));
    proto_build::compile_admin_v1(PROTO_ROOT, |builder| {
        builder.build_client(false).build_server(false).file_descriptor_set_path(&descriptors_path)
    })?;

    let descriptors = std::fs::read(&descriptors_path)?;
    let admin = proto_build::load_admin_service(&descriptors)?;
    let rpcs = admin.rpc_names();

    let mut out = String::new();
    writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]")?;
    writeln!(out, "pub enum Rpc {{")?;
    for rpc in &rpcs {
        writeln!(out, "    {rpc},")?;
    }
    writeln!(out, "}}")?;
    writeln!(out)?;
    writeln!(out, "impl Rpc {{")?;
    writeln!(out, "    pub const ALL: [Self; {}] = [", rpcs.len())?;
    for rpc in &rpcs {
        writeln!(out, "        Self::{rpc},")?;
    }
    writeln!(out, "    ];")?;
    writeln!(out)?;
    writeln!(out, "    #[must_use]")?;
    writeln!(out, "    pub const fn name(self) -> &'static str {{")?;
    writeln!(out, "        match self {{")?;
    for rpc in &rpcs {
        writeln!(out, "            Self::{rpc} => \"{rpc}\",")?;
    }
    writeln!(out, "        }}")?;
    writeln!(out, "    }}")?;
    writeln!(out, "}}")?;

    std::fs::write(out_dir.join("admin_rpcs.rs"), out)?;
    Ok(())
}
