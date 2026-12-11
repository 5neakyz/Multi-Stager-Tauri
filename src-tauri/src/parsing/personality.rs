//! Personality file parsing (doc 02 §10).
//!
//! Expected server IPs = every valid IPv4 on a `HostIP` / `DVRHostIP` line,
//! de-duplicated, order kept. `PersonalityVer` is surfaced in the step list so
//! the operator can catch a wrong file before running (N-8).

use std::net::Ipv4Addr;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

static HOST_IP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:HostIP|DVRHostIP)\s+([0-9]{1,3}(?:\.[0-9]{1,3}){3})\s*$").unwrap()
});
static PERS_VER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*PersonalityVer\s+(\S+)").unwrap());

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalityInfo {
    pub server_ips: Vec<String>,
    pub personality_ver: Option<String>,
}

pub fn parse_text(text: &str) -> PersonalityInfo {
    let mut info = PersonalityInfo::default();
    for line in text.lines() {
        if let Some(c) = HOST_IP.captures(line) {
            let ip = c[1].to_string();
            if ip.parse::<Ipv4Addr>().is_ok() && !info.server_ips.contains(&ip) {
                info.server_ips.push(ip);
            }
        } else if info.personality_ver.is_none()
            && let Some(c) = PERS_VER.captures(line)
        {
            info.personality_ver = Some(c[1].to_string());
        }
    }
    info
}

/// Read and parse a personality file. Missing/unreadable → empty info.
pub fn read_file(path: &str) -> PersonalityInfo {
    match std::fs::read(path) {
        Ok(bytes) => parse_text(&String::from_utf8_lossy(&bytes)),
        Err(_) => PersonalityInfo::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_doc_example() {
        let text = "CONFIG\r\n\r\nHostIP              172.17.168.157\r\nHostPort            5432\r\n\
DVRHostIP   10.0.0.1\r\nHostIP 172.17.168.157\r\nHostIP 999.1.1.1\r\n\
PersonalityVer      SG14_NO_CAN_MICROLISE_STOCK_Rev_1\r\n# banner\r\n";
        let info = parse_text(text);
        assert_eq!(info.server_ips, vec!["172.17.168.157", "10.0.0.1"]);
        assert_eq!(
            info.personality_ver.as_deref(),
            Some("SG14_NO_CAN_MICROLISE_STOCK_Rev_1")
        );
    }

    #[test]
    fn missing_file_is_empty() {
        assert_eq!(
            read_file("Z:/definitely/not/here.txt"),
            PersonalityInfo::default()
        );
    }
}
