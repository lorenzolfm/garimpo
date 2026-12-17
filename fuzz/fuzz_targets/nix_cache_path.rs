#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| fuzz::nix_cache_path::run(data));
