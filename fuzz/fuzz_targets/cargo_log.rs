#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| fuzz::cargo_log::run(data));
