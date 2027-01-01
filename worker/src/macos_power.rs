use tokio::io::AsyncReadExt as _;

const POWER_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const POWER_OUTPUT_BYTES_MAX: usize = 1_048_576;
const IOPM_POWER_ON: u32 = 0x02;
const SYSTEM_CAPABILITY_CPU: u32 = 0x01;
const SYSTEM_CAPABILITY_GRAPHICS: u32 = 0x02;

const _: () = assert!(!POWER_CMD_TIMEOUT.is_zero());
const _: () = assert!(POWER_OUTPUT_BYTES_MAX > 0);
const _: () = assert!(SYSTEM_CAPABILITY_CPU & SYSTEM_CAPABILITY_GRAPHICS == 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacosPowerState {
    FullWake,
    DarkWake,
    Sleeping,
    Unknown,
}

impl MacosPowerState {
    #[must_use]
    pub const fn allows_admission(self) -> bool {
        matches!(self, Self::FullWake)
    }

    #[must_use]
    pub fn veto(self) -> Option<crate::gate::GateVeto> {
        let reason = match self {
            Self::FullWake => return None,
            Self::DarkWake => "macOS host is sleeping (Dark Wake)",
            Self::Sleeping => "macOS host is sleeping or transitioning to sleep",
            Self::Unknown => "macOS power state unavailable",
        };
        Some(crate::gate::GateVeto {
            kind: crate::proto::WorkerGateKind::Power,
            reason: reason.to_owned(),
        })
    }
}

fn decimal(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.len() > 10 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

struct RootPower {
    current: u32,
    maximum: u32,
    flags: u32,
}

fn power_fields(dict: &str) -> Option<RootPower> {
    let mut current = None;
    let mut maximum = None;
    let mut flags = None;
    for field in dict.strip_prefix('{')?.strip_suffix('}')?.split(',') {
        let (name, value) = field.split_once('=')?;
        let slot = match name.trim() {
            "\"CurrentPowerState\"" => &mut current,
            "\"MaxPowerState\"" => &mut maximum,
            "\"CapabilityFlags\"" => &mut flags,
            "\"MachineState\"" | "\"DesiredPowerState\"" => return None,
            _ => continue,
        };
        if slot.replace(decimal(value)?).is_some() {
            return None;
        }
    }
    Some(RootPower { current: current?, maximum: maximum?, flags: flags? })
}

#[must_use]
pub fn parse_iopm_root_domain_power_state(text: &str) -> MacosPowerState {
    if text.len() > POWER_OUTPUT_BYTES_MAX {
        return MacosPowerState::Unknown;
    }
    let mut lines = text.trim_start().lines();
    let Some(root) = lines.next().and_then(|line| line.strip_prefix("+-o ")) else {
        return MacosPowerState::Unknown;
    };
    if root.split_whitespace().next() != Some("IOPMrootDomain") {
        return MacosPowerState::Unknown;
    }
    let mut power = None;
    let mut capabilities = None;
    for line in lines {
        let line = line.trim_start_matches([' ', '|', '\t']);
        if line.starts_with("+-o ") {
            return MacosPowerState::Unknown;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim_end() {
            "\"IOPowerManagement\"" if power.is_none() => power = Some(value.trim()),
            "\"System Capabilities\"" if capabilities.is_none() => capabilities = Some(value),
            "\"IOPowerManagement\"" | "\"System Capabilities\"" => return MacosPowerState::Unknown,
            _ => {},
        }
    }
    let Some(RootPower { current, maximum, flags }) = power.and_then(power_fields) else {
        return MacosPowerState::Unknown;
    };
    match current {
        0..=2 => MacosPowerState::Sleeping,
        3 => MacosPowerState::DarkWake,
        4 if maximum == 4 && flags & IOPM_POWER_ON != 0 => match capabilities.and_then(decimal) {
            Some(bits) if bits & SYSTEM_CAPABILITY_CPU == 0 => MacosPowerState::Sleeping,
            Some(bits) if bits & SYSTEM_CAPABILITY_GRAPHICS == 0 => MacosPowerState::DarkWake,
            Some(_) => MacosPowerState::FullWake,
            None => MacosPowerState::Unknown,
        },
        _ => MacosPowerState::Unknown,
    }
}

#[must_use]
pub fn parse_pmset_ac_power(text: &str) -> Option<bool> {
    match text.lines().next()?.trim() {
        "Now drawing from 'AC Power'" => Some(true),
        "Now drawing from 'Battery Power'" => Some(false),
        _ => None,
    }
}

async fn probe(binary: &std::path::Path, args: &[&str]) -> Option<String> {
    assert!(binary.is_absolute());
    let run = async {
        let mut child = tokio::process::Command::new(binary)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let limit = u64::try_from(POWER_OUTPUT_BYTES_MAX).ok()? + 1;
        let mut text = String::new();
        child.stdout.take()?.take(limit).read_to_string(&mut text).await.ok()?;
        if text.len() > POWER_OUTPUT_BYTES_MAX || !child.wait().await.ok()?.success() {
            return None;
        }
        Some(text)
    };
    tokio::time::timeout(POWER_CMD_TIMEOUT, run).await.ok()?
}

pub(crate) async fn ioreg(class: &str) -> Option<String> {
    let args = ["-r", "-c", class, "-d", "1", "-w", "0"];
    probe(std::path::Path::new("/usr/sbin/ioreg"), &args).await
}

pub async fn check_power_state() -> MacosPowerState {
    match ioreg("IOPMrootDomain").await {
        Some(text) => parse_iopm_root_domain_power_state(&text),
        None => MacosPowerState::Unknown,
    }
}

pub async fn check_ac_power() -> Option<bool> {
    let text = probe(std::path::Path::new("/usr/bin/pmset"), &["-g", "batt"]).await?;
    parse_pmset_ac_power(&text)
}

#[cfg(test)]
mod tests {
    const AWAKE: &str = "\
+-o IOPMrootDomain  <class IOPMrootDomain, id 0x100000100, registered, matched, active>
  | {
  |   \"IOPowerManagement\" = {\"ChildrenPowerState\"=0,\"DevicePowerState\"=4,\
\"CurrentPowerState\"=4,\"CapabilityFlags\"=2,\"MaxPowerState\"=4}
  |   \"System Capabilities\" = 15
  | }
";

    #[test]
    fn root_domain_needs_cpu_and_graphics_for_full_wake() {
        let state = super::parse_iopm_root_domain_power_state(AWAKE);
        assert_eq!(state, super::MacosPowerState::FullWake);
        assert!(state.allows_admission());
        assert_eq!(state.veto(), None);

        for doze in [
            AWAKE.replace("= 15", "= 9"),
            AWAKE.replace("CurrentPowerState\"=4", "CurrentPowerState\"=3"),
        ] {
            let state = super::parse_iopm_root_domain_power_state(&doze);
            assert_eq!(state, super::MacosPowerState::DarkWake);
            assert!(!state.allows_admission());
            let veto = state.veto().expect("Dark Wake must veto admission");
            assert_eq!(veto.kind, crate::proto::WorkerGateKind::Power);
            assert!(veto.reason.contains("Dark Wake"), "reason: {}", veto.reason);
        }
    }

    #[test]
    fn sleep_transition_and_unknown_output_fail_closed() {
        for raw in [
            AWAKE.replace("= 15", "= 0"),
            AWAKE.replace("CurrentPowerState\"=4", "CurrentPowerState\"=2"),
        ] {
            let state = super::parse_iopm_root_domain_power_state(&raw);
            assert_eq!(state, super::MacosPowerState::Sleeping);
            assert!(!state.allows_admission());
        }

        for invalid in [
            String::new(),
            AWAKE.replace("+-o IOPMrootDomain", "+-o IOPMrootDomainOther"),
            AWAKE.replace("CurrentPowerState\"=4", "CurrentPowerState\"=4oops"),
            AWAKE.replace("CurrentPowerState\"=4", "CurrentPowerState\"=5"),
            AWAKE.replace("MaxPowerState\"=4", "MaxPowerState\"=5"),
            AWAKE.replace("\"CapabilityFlags\"=2,", ""),
            AWAKE.replace("Flags\"=2", "Flags\"=0"),
            AWAKE.replace("Flags\"=2", "Flags\"=4294967298"),
            AWAKE.replace("= 15", "= 15junk"),
            AWAKE.replace("System Capabilities", "Other"),
            AWAKE.replace("=4}", "=4,\"DesiredPowerState\"=2}"),
            AWAKE.replace("=4}", "=4,\"MachineState\"=10}"),
            AWAKE.replace("=4}", "=4,\"CurrentPowerState\"=2}"),
            AWAKE.replace("=4}", "=4"),
        ] {
            let state = super::parse_iopm_root_domain_power_state(&invalid);
            assert_eq!(state, super::MacosPowerState::Unknown, "{invalid}");
            assert!(!state.allows_admission());
            assert_eq!(state.veto().unwrap().kind, crate::proto::WorkerGateKind::Power);
        }
    }

    #[test]
    fn parses_pmset_ac_and_battery_power() {
        assert_eq!(
            super::parse_pmset_ac_power(
                "Now drawing from 'AC Power'\n -InternalBattery-0 100%; charged"
            ),
            Some(true)
        );
        assert_eq!(
            super::parse_pmset_ac_power(
                "Now drawing from 'Battery Power'\nAC Power adapter: none\n"
            ),
            Some(false)
        );
        assert_eq!(
            super::parse_pmset_ac_power("unexpected output\nNow drawing from 'AC Power'"),
            None
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_probe_stops_at_the_deadline() {
        let start = tokio::time::Instant::now();
        let shell = std::path::Path::new("/bin/sh");
        let output = super::probe(shell, &["-c", "exec sleep 60"]).await;
        assert_eq!(output, None);
        assert_eq!(start.elapsed(), super::POWER_CMD_TIMEOUT);
    }

    #[tokio::test]
    async fn failed_and_oversized_probes_are_unavailable() {
        let missing = std::path::Path::new("/nonexistent/garimpo-no-such-ioreg");
        assert_eq!(super::probe(missing, &["-r"]).await, None);
        let shell = std::path::Path::new("/bin/sh");
        assert_eq!(super::probe(shell, &["-c", "echo partial; exit 1"]).await, None);
        for size in [super::POWER_OUTPUT_BYTES_MAX, super::POWER_OUTPUT_BYTES_MAX + 1] {
            let command = format!("head -c {size} /dev/zero");
            let output = super::probe(shell, &["-c", &command]).await;
            assert_eq!(output.is_some(), size == super::POWER_OUTPUT_BYTES_MAX);
        }
    }
}
