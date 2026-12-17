#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| fuzz::mcp_jsonrpc::run(data));
