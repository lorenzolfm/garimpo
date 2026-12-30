const POWER_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const IOPM_FULL_WAKE_STATE: u32 = 4;
const IOPM_DARK_WAKE_STATE: u32 = 3;
const IOPM_DEVICE_USABLE_FLAG: u32 = 0x8000;

const _: () = assert!(!POWER_CMD_TIMEOUT.is_zero());
const _: () = assert!(IOPM_DARK_WAKE_STATE < IOPM_FULL_WAKE_STATE);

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

fn parse_named_u32(dict: &str, key: &str) -> Option<u32> {
    let (_, rest) = dict.split_once(key)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn extract_iopower_management_dict(text: &str) -> Option<&str> {
    let mut in_root_domain = !text.contains("+-o ");
    for line in text.lines() {
        if let Some(after_node) = line.split_once("+-o ").map(|(_, rest)| rest) {
            in_root_domain = after_node.starts_with("IOPMrootDomain");
        }
        if !in_root_domain {
            continue;
        }
        if let Some((_, rhs)) = line.split_once("\"IOPowerManagement\"") {
            let rhs = rhs.trim_start().strip_prefix('=')?.trim_start();
            let inside = rhs.strip_prefix('{')?;
            let (dict, _) = inside.split_once('}')?;
            return Some(dict);
        }
    }
    None
}

#[must_use]
pub fn parse_iopm_root_domain_power_state(text: &str) -> MacosPowerState {
    let Some(dict) = extract_iopower_management_dict(text) else {
        return MacosPowerState::Unknown;
    };
    let Some(current) = parse_named_u32(dict, "\"CurrentPowerState\"") else {
        return MacosPowerState::Unknown;
    };
    let max_state = parse_named_u32(dict, "\"MaxPowerState\"");
    let capability_flags = parse_named_u32(dict, "\"CapabilityFlags\"");

    if current == IOPM_DARK_WAKE_STATE {
        return MacosPowerState::DarkWake;
    }
    if current < IOPM_DARK_WAKE_STATE {
        return MacosPowerState::Sleeping;
    }
    if max_state.is_some_and(|max| current < max) {
        return MacosPowerState::Sleeping;
    }
    if current >= IOPM_FULL_WAKE_STATE {
        if capability_flags.is_some_and(|flags| flags & IOPM_DEVICE_USABLE_FLAG == 0) {
            return MacosPowerState::DarkWake;
        }
        return MacosPowerState::FullWake;
    }
    MacosPowerState::Unknown
}

#[must_use]
pub fn parse_pmset_ac_power(text: &str) -> Option<bool> {
    if text.contains("Now drawing from 'AC Power'") {
        Some(true)
    } else if text.contains("Now drawing from 'Battery Power'") {
        Some(false)
    } else {
        None
    }
}

pub async fn check_power_state_with_binary(ioreg: &std::path::Path) -> MacosPowerState {
    let output = tokio::time::timeout(
        POWER_CMD_TIMEOUT,
        tokio::process::Command::new(ioreg)
            .args(["-r", "-c", "IOPMrootDomain", "-d", "1"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        return MacosPowerState::Unknown;
    };
    if !output.status.success() {
        return MacosPowerState::Unknown;
    }
    parse_iopm_root_domain_power_state(&String::from_utf8_lossy(&output.stdout))
}

pub async fn check_power_state() -> MacosPowerState {
    check_power_state_with_binary(std::path::Path::new("ioreg")).await
}

pub async fn check_power_state_veto() -> Option<crate::gate::GateVeto> {
    check_power_state().await.veto()
}

pub async fn check_ac_power_with_binary(pmset: &std::path::Path) -> Option<bool> {
    let output = tokio::time::timeout(
        POWER_CMD_TIMEOUT,
        tokio::process::Command::new(pmset)
            .args(["-g", "batt"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        return None;
    };
    if !output.status.success() {
        return None;
    }
    parse_pmset_ac_power(&String::from_utf8_lossy(&output.stdout))
}

pub async fn check_ac_power() -> Option<bool> {
    check_ac_power_with_binary(std::path::Path::new("pmset")).await
}

#[cfg(test)]
mod tests {
    use super::{
        MacosPowerState, check_ac_power_with_binary, check_power_state_with_binary,
        parse_iopm_root_domain_power_state, parse_pmset_ac_power,
    };

    #[test]
    fn full_wake_iopm_root_domain_allows_admission() {
        let output = "\
+-o IOPMrootDomain  <class IOPMrootDomain, id 0x100000100, registered, matched, active>
  | {
  |   \"IOPowerManagement\" = {\"CapabilityFlags\"=32768,\"MaxPowerState\"=4,\
\"CurrentPowerState\"=4}
  |   \"Wake Type\" = \"User\"
  | }
";
        let state = parse_iopm_root_domain_power_state(output);
        assert_eq!(state, MacosPowerState::FullWake);
        assert!(state.allows_admission());
        assert_eq!(state.veto(), None);
    }

    #[test]
    fn dark_wake_iopm_root_domain_vetoes_admission_with_power_kind() {
        let doze = "\
+-o IOPMrootDomain  <class IOPMrootDomain, id 0x100000100, registered, matched, active>
  | {
  |   \"IOPowerManagement\" = {\"CapabilityFlags\"=0,\"MaxPowerState\"=4,\"CurrentPowerState\"=3}
  |   \"Wake Type\" = \"Maintenance\"
  | }
";
        let state = parse_iopm_root_domain_power_state(doze);
        assert_eq!(state, MacosPowerState::DarkWake);
        assert!(!state.allows_admission());
        let veto = state.veto().expect("Dark Wake must veto admission");
        assert_eq!(veto.kind, crate::proto::WorkerGateKind::Power);
        assert!(veto.reason.contains("Dark Wake"), "reason: {}", veto.reason);

        let dark_cap_zero = "\
  |   \"IOPowerManagement\" = {\"CurrentPowerState\"=4,\"MaxPowerState\"=4,\"CapabilityFlags\"=0}
";
        let state = parse_iopm_root_domain_power_state(dark_cap_zero);
        assert_eq!(state, MacosPowerState::DarkWake);
        assert!(!state.allows_admission());
        assert_eq!(state.veto().unwrap().kind, crate::proto::WorkerGateKind::Power);
    }

    #[test]
    fn sleep_transition_and_unknown_output_fail_closed() {
        for raw in [
            "\"IOPowerManagement\" = {\"CapabilityFlags\"=0,\"MaxPowerState\"=4,\
             \"CurrentPowerState\"=2}",
            "\"IOPowerManagement\" = {\"CapabilityFlags\"=0,\"MaxPowerState\"=4,\
             \"CurrentPowerState\"=0}",
        ] {
            let state = parse_iopm_root_domain_power_state(raw);
            assert_eq!(state, MacosPowerState::Sleeping, "{raw}");
            assert!(!state.allows_admission());
            assert_eq!(state.veto().unwrap().kind, crate::proto::WorkerGateKind::Power);
        }

        for invalid in [
            "",
            "\"IOPowerManagement\" = {\"CapabilityFlags\"=32768}",
            "\"IOPowerManagement\" = {\"CurrentPowerState\"=garbage}",
            "+-o OtherService <class Other>\n  | \"IOPowerManagement\" = {\"CurrentPowerState\"=4}",
        ] {
            let state = parse_iopm_root_domain_power_state(invalid);
            assert_eq!(state, MacosPowerState::Unknown, "{invalid}");
            assert!(!state.allows_admission());
            assert_eq!(state.veto().unwrap().kind, crate::proto::WorkerGateKind::Power);
        }
    }

    #[test]
    fn parses_pmset_ac_and_battery_power() {
        assert_eq!(
            parse_pmset_ac_power("Now drawing from 'AC Power'\n -InternalBattery-0 100%; charged"),
            Some(true)
        );
        assert_eq!(
            parse_pmset_ac_power("Now drawing from 'Battery Power'\nAC Power adapter: none\n"),
            Some(false)
        );
        assert_eq!(parse_pmset_ac_power("unexpected output"), None);
    }

    #[tokio::test]
    async fn missing_or_failing_power_binaries_fail_closed() {
        let missing = std::path::Path::new("/nonexistent/garimpo-no-such-ioreg");
        assert_eq!(check_power_state_with_binary(missing).await, MacosPowerState::Unknown);
        assert_eq!(check_ac_power_with_binary(missing).await, None);
    }
}
