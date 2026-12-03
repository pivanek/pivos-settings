//! Date and time through systemd's timedatectl: reading needs no rights, changes run
//! with sudo in a terminal (PivOS has no polkit agent to ask for the password).

use std::process::Command;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub timezone: String,
    /// the hardware clock keeps local time (what Windows does), not UTC
    pub local_rtc: bool,
    /// an NTP service is installed (systemd-timesyncd)
    pub can_ntp: bool,
    pub ntp: bool,
    pub synced: bool,
}

/// Output of `timedatectl show`.
fn parse(text: &str) -> State {
    let get = |key: &str| {
        text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.trim().to_string()))
    };
    let yes = |key: &str| get(key).as_deref() == Some("yes");
    State {
        timezone: get("Timezone").unwrap_or_default(),
        local_rtc: yes("LocalRTC"),
        can_ntp: yes("CanNTP"),
        ntp: yes("NTP"),
        synced: yes("NTPSynchronized"),
    }
}

fn run(args: &[&str]) -> Result<String, String> {
    let out = Command::new("timedatectl")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("cannot run timedatectl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn query() -> Result<State, String> {
    run(&["show"]).map(|t| parse(&t))
}

/// All time zones, e.g. "Europe/Prague".
pub fn zones() -> Vec<String> {
    run(&["list-timezones"]).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

/// One sudo line that changes what differs between `old` and `new`; None when nothing
/// does or the zone is not one of `zones` (it goes into a shell command).
pub fn script(old: &State, new: &State, zones: &[String]) -> Option<String> {
    let mut steps = Vec::new();
    if new.timezone != old.timezone {
        if !zones.iter().any(|z| *z == new.timezone) {
            return None;
        }
        steps.push(format!("sudo timedatectl set-timezone {}", new.timezone));
    }
    if new.ntp != old.ntp {
        steps.push(format!("sudo timedatectl set-ntp {}", new.ntp));
    }
    if new.local_rtc != old.local_rtc {
        // --adjust-system-clock: the hardware clock is read again in the new way
        steps.push(format!("sudo timedatectl set-local-rtc {} --adjust-system-clock", new.local_rtc));
    }
    (!steps.is_empty()).then(|| steps.join(" && "))
}

/// Text for `pivos-settings time`.
pub fn as_text(s: &State) -> String {
    let on = |b: bool| if b { "yes" } else { "no" };
    format!(
        "timezone   {}\nntp        {} (synchronised: {}, available: {})\nlocal rtc  {}\n",
        s.timezone,
        on(s.ntp),
        on(s.synced),
        on(s.can_ntp),
        on(s.local_rtc)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_show() {
        let s = parse("Timezone=Europe/Prague\nLocalRTC=no\nCanNTP=yes\nNTP=yes\nNTPSynchronized=no\nTimeUSec=Thu\n");
        assert_eq!(
            s,
            State { timezone: "Europe/Prague".into(), local_rtc: false, can_ntp: true, ntp: true, synced: false }
        );
    }

    #[test]
    fn script_has_only_the_changes() {
        let zones = vec!["Europe/Prague".to_string(), "UTC".to_string()];
        let old = parse("Timezone=Europe/Prague\nNTP=yes\nLocalRTC=no\n");
        assert_eq!(script(&old, &old, &zones), None);
        let new = State { timezone: "UTC".into(), local_rtc: true, ..old.clone() };
        assert_eq!(
            script(&old, &new, &zones).as_deref(),
            Some("sudo timedatectl set-timezone UTC && sudo timedatectl set-local-rtc true --adjust-system-clock")
        );
        let bad = State { timezone: "UTC; rm -rf ~".into(), ..old.clone() };
        assert_eq!(script(&old, &bad, &zones), None);
        let ntp = State { ntp: false, ..old.clone() };
        assert_eq!(script(&old, &ntp, &zones).as_deref(), Some("sudo timedatectl set-ntp false"));
    }
}
