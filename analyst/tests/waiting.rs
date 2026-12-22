#![cfg(test)]

use std::io::BufRead as _;

struct Runner {
    child: std::process::Child,
    home: std::path::PathBuf,
}

impl Drop for Runner {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(std::fs::remove_dir_all(&self.home));
    }
}

#[test]
fn a_runner_without_a_token_file_stays_up_until_sigterm() {
    let home = std::env::temp_dir().join(format!("analyst-waiting-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let token_file = home.join("pairing-token");
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_garimpo-analyst"))
        .args(["run", "--server", "http://127.0.0.1:1", "--mcp-url", "http://127.0.0.1:1/mcp"])
        .arg("--state-dir")
        .arg(home.join("state"))
        .arg("--token-file")
        .arg(&token_file)
        .env_clear()
        .env("HOME", &home)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut runner = Runner { child, home };
    let mut log = std::io::BufReader::new(runner.child.stderr.take().unwrap()).lines();
    let told = log.next().unwrap().unwrap();
    assert!(told.contains("waiting for the token file"), "{told}");
    assert!(told.contains(token_file.to_str().unwrap()), "{told}");
    assert!(runner.child.try_wait().unwrap().is_none());

    let pid = rustix::process::Pid::from_child(&runner.child);
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    assert!(runner.child.wait().unwrap().success());
    assert!(!runner.home.join("state/credential").exists());
}

#[test]
fn a_runner_refuses_a_state_dir_in_use() {
    let home = std::env::temp_dir().join(format!("analyst-busy-{}", std::process::id()));
    let state_dir = home.join("state");
    let root = garimpo_analyst::work_dir::WorkRoot::open(state_dir.join("work")).unwrap();
    let ended = std::process::Command::new(env!("CARGO_BIN_EXE_garimpo-analyst"))
        .args(["run", "--server", "http://127.0.0.1:1", "--mcp-url", "http://127.0.0.1:1/mcp"])
        .arg("--state-dir")
        .arg(&state_dir)
        .env_clear()
        .env("HOME", &home)
        .output()
        .unwrap();
    drop(root);
    std::fs::remove_dir_all(&home).unwrap();
    assert!(!ended.status.success());
    let told = String::from_utf8(ended.stderr).unwrap();
    assert!(told.contains("another garimpo-analyst is using it"), "{told}");
}
