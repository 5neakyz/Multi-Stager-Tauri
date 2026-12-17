//! DVR firmware update (Setup → DVR update, DVR Monitor → Update).
//!
//! * The package version, from the `.deb` file name (`dvr_2.18-9_pkg.deb` →
//!   `2.18-9`) or, failing that, from the `Version:` line of the package's
//!   `control` file.
//! * Comparing it with the DVR Commissioning screen's `F/W Version`
//!   (`1.0.1_2.18-9`: the part after the last `_` is the package version).
//! * The tracker's **DVR Firmware Update** screen (`ESC 9 e u`), parsed into a
//!   [`UpdateScreen`]. Layout (from `docs/example_logs/dodgy-dvr-update-commision`):
//!
//! ```text
//!                  DVR Firmware Update
//!
//! [c] Cancel in-progress update or return to start
//! [u] Update DVR with stored package
//!
//! Starting Version: [1.0.1_2.18-1]          (not always drawn)
//! Current Version : [1.0.1_2.18-1]
//!
//! Retries  : 0, from state: 16, error code: 0
//! State    : 7, sending package
//! Progress : 7992/488688                     (states 7 and 8 only)
//! Time (s) : 2
//!
//! [=====                                             ]
//! ```
//!
//! States seen on real units: 0 no package stored, 1 package validating,
//! 3 package stored (press `u`), 5 waiting for DVR response, 7 / 8 sending
//! package, 9 DVR validating, 10 update sent, DVR rebooting (press `c`).

use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

/// Screen title: the detection marker.
pub const TITLE: &str = "DVR Firmware Update";

/// Update screen states (the number on the `State    :` line).
pub mod state {
    pub const NO_PACKAGE: u32 = 0;
    pub const VALIDATING: u32 = 1;
    pub const STORED: u32 = 3;
    pub const WAITING_FOR_DVR: u32 = 5;
    pub const SENDING: u32 = 7;
    pub const SENDING_LAST: u32 = 8;
    pub const DVR_VALIDATING: u32 = 9;
    pub const SENT: u32 = 10;
}

/// `2.18-9`: dotted numbers, a dash, a build number.
static NAME_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+(?:\.[0-9]+)+-[0-9]+").unwrap());
static STATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*State\s*:\s*(\d+)\s*,?\s*(.*?)\s*$").unwrap());
static RETRIES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Retries\s*:\s*(\d+)\s*,\s*from state\s*:\s*(\d+)\s*,\s*error code\s*:\s*(\d+)")
        .unwrap()
});
static STARTING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Starting Version\s*:\s*\[([^\]\r\n]*)\]").unwrap());
static CURRENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Current Version\s*:\s*\[([^\]\r\n]*)\]").unwrap());
static PROGRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Progress\s*:\s*(\d+)\s*/\s*(\d+)").unwrap());

/// The package version in a file name: `dvr_2.18-9_pkg.deb` → `2.18-9`.
pub fn version_from_name(file_name: &str) -> Option<String> {
    NAME_VERSION.find(file_name).map(|m| m.as_str().to_string())
}

/// The package version for the file at `path`: from its name, else from the
/// `.deb`'s control file.
pub fn package_version(path: &str) -> Option<String> {
    let name = Path::new(path).file_name()?.to_string_lossy().into_owned();
    version_from_name(&name).or_else(|| std::fs::read(path).ok().and_then(|d| version_in_deb(&d)))
}

/// The `Version:` of a Debian package (an `ar` archive holding
/// `control.tar.gz`). `None` for anything else, including packages whose
/// control archive is xz / zstd compressed.
pub fn version_in_deb(data: &[u8]) -> Option<String> {
    let control = ar_member(data, "control.tar.gz")?;
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(control)
        .take(4 * 1024 * 1024)
        .read_to_end(&mut tar)
        .ok()?;
    let text = tar_member(&tar, "control")?;
    String::from_utf8_lossy(text).lines().find_map(|l| {
        l.strip_prefix("Version:")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

/// A member of an `ar` archive (`!<arch>\n`, 60-byte headers, even padding).
fn ar_member<'a>(data: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut at = data.strip_prefix(b"!<arch>\n".as_slice())?;
    while at.len() >= 60 {
        let (header, rest) = at.split_at(60);
        let member = String::from_utf8_lossy(&header[..16]);
        let size: usize = String::from_utf8_lossy(&header[48..58]).trim().parse().ok()?;
        let body = rest.get(..size)?;
        if member.trim_end().trim_end_matches('/') == name {
            return Some(body);
        }
        at = rest.get(size + size % 2..).unwrap_or_default();
    }
    None
}

/// A file in a tar archive, by its name with any leading `./`.
fn tar_member<'a>(tar: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut at = 0;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|&b| b == 0) {
            return None;
        }
        let end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let member = String::from_utf8_lossy(&header[..end]);
        let size_text = String::from_utf8_lossy(&header[124..136]);
        let size = usize::from_str_radix(size_text.trim_matches(|c: char| c == '\0' || c == ' '), 8).ok()?;
        let body = at + 512;
        if member.trim_start_matches("./") == name {
            return tar.get(body..body + size);
        }
        at = body + size.div_ceil(512) * 512;
    }
    None
}

/// Does the DVR's `F/W Version` (`1.0.1_2.18-9`) match the package version
/// (`2.18-9`, or the full `1.0.1_2.18-9`)?
pub fn fw_matches(fw: &str, package: &str) -> bool {
    let (fw, package) = (fw.trim(), package.trim());
    if fw.is_empty() || package.is_empty() {
        return false;
    }
    fw == package || fw.rsplit('_').next() == Some(package)
}

/// One frame of the DVR Firmware Update screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateScreen {
    pub state: u32,
    /// `sending package`, `package stored. Press [u] to update`…
    pub text: String,
    pub retries: Option<u32>,
    pub from_state: Option<u32>,
    pub error_code: Option<u32>,
    pub starting_version: Option<String>,
    pub current_version: Option<String>,
    /// Bytes sent to the DVR / package size (states 7 and 8).
    pub progress: Option<(u64, u64)>,
}

impl UpdateScreen {
    /// `State 7, sending package`.
    pub fn describe(&self) -> String {
        if self.text.is_empty() {
            format!("State {}", self.state)
        } else {
            format!("State {}, {}", self.state, self.text)
        }
    }
}

fn last<'a>(re: &Regex, text: &'a str) -> Option<regex::Captures<'a>> {
    re.captures_iter(text).last()
}

fn version(re: &Regex, text: &str) -> Option<String> {
    last(re, text)
        .map(|c| c[1].trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Parse the DVR Firmware Update screen. `None` unless it holds the title and
/// a `State` line (the unit draws the title on its own first, then the rest).
/// When the text holds more than one frame, the last one wins.
pub fn parse_update_screen(text: &str) -> Option<UpdateScreen> {
    let title = text.rfind(TITLE)?;
    // Only what follows the last title belongs to the current frame.
    let frame = &text[title..];
    let s = last(&STATE, frame)?;
    let retries = last(&RETRIES, frame);
    let num = |i: usize| retries.as_ref().and_then(|c| c[i].parse().ok());
    Some(UpdateScreen {
        state: s[1].parse().ok()?,
        text: s[2].to_string(),
        retries: num(1),
        from_state: num(2),
        error_code: num(3),
        starting_version: version(&STARTING, frame),
        current_version: version(&CURRENT, frame),
        progress: last(&PROGRESS, frame).and_then(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?))),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    const SENDING: &str = "\x1b[2J\t\t\t DVR Firmware Update\r\n\x1b[2J\t\t DVR Firmware Update\r\n\r\n\
[c] Cancel in-progress update or return to start\r\n\
[u] Update DVR with stored package\r\n\r\n\
Starting Version: [1.0.1_2.18-1]\r\n\
Current Version : [1.0.1_2.18-1]\r\n\r\n\
Retries  : 0, from state: 16, error code: 0\r\n\
State    : 7, sending package\r\n\
Progress : 7992/488688\r\n\
Time (s) : 2\r\n\r\n\
[                                                  ]";

    #[test]
    fn versions_from_names() {
        assert_eq!(version_from_name("dvr_2.18-9_pkg.deb").as_deref(), Some("2.18-9"));
        assert_eq!(version_from_name("dvr_1.0.1_2.20-11.deb").as_deref(), Some("2.20-11"));
        assert_eq!(version_from_name("dvr_pkg.deb"), None);
        assert_eq!(version_from_name("dvr_2.18.deb"), None);
    }

    #[test]
    fn firmware_comparison() {
        assert!(fw_matches("1.0.1_2.18-9", "2.18-9"));
        assert!(fw_matches("1.0.1_2.18-9", "1.0.1_2.18-9"));
        assert!(!fw_matches("1.0.1_2.18-1", "2.18-9"));
        assert!(!fw_matches("1.0.1_2.18-91", "2.18-9"));
        assert!(!fw_matches("", "2.18-9"));
        assert!(!fw_matches("1.0.1_2.18-9", ""));
    }

    #[test]
    fn parses_the_sending_frame() {
        let s = parse_update_screen(SENDING).unwrap();
        assert_eq!(s.state, state::SENDING);
        assert_eq!(s.text, "sending package");
        assert_eq!((s.retries, s.from_state, s.error_code), (Some(0), Some(16), Some(0)));
        assert_eq!(s.starting_version.as_deref(), Some("1.0.1_2.18-1"));
        assert_eq!(s.current_version.as_deref(), Some("1.0.1_2.18-1"));
        assert_eq!(s.progress, Some((7992, 488688)));
        assert_eq!(s.describe(), "State 7, sending package");
    }

    #[test]
    fn title_alone_and_other_screens_are_not_frames() {
        assert_eq!(parse_update_screen("\x1b[2J\t\t\t DVR Firmware Update\r\n"), None);
        assert_eq!(parse_update_screen("Main Menu\r\nState    : 3, x"), None);
    }

    #[test]
    fn stored_frame_without_versions_and_the_last_frame_wins() {
        let text = "DVR Firmware Update\r\nState    : 0, no package stored, use the Download screen\r\n\
DVR Firmware Update\r\n\r\nRetries  : 0, from state: 16, error code: 0\r\n\
State    : 3, package stored. Press [u] to update\r\n";
        let s = parse_update_screen(text).unwrap();
        assert_eq!(s.state, state::STORED);
        assert_eq!(s.text, "package stored. Press [u] to update");
        assert_eq!(s.current_version, None);
        assert_eq!(s.progress, None);
        let s = parse_update_screen(
            "DVR Firmware Update\r\nState    : 10, Update sent. DVR rebooting. Press [c] to reset screen\r\n",
        )
        .unwrap();
        assert_eq!(s.state, state::SENT);
    }

    /// A minimal `.deb`: `ar` with `debian-binary` and a gzipped tar holding `./control`.
    pub fn deb_with_version(version: &str) -> Vec<u8> {
        let control = format!("Package: dvr\nVersion: {version}\nArchitecture: armhf\n");
        let mut tar = vec![0u8; 512];
        tar[..9].copy_from_slice(b"./control");
        let size = format!("{:011o}\0", control.len());
        tar[124..136].copy_from_slice(size.as_bytes());
        tar.extend_from_slice(control.as_bytes());
        tar.resize(512 + control.len().div_ceil(512) * 512 + 1024, 0);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        let gz = gz.finish().unwrap();
        let mut deb = b"!<arch>\n".to_vec();
        for (name, body) in [("debian-binary", b"2.0\n".to_vec()), ("control.tar.gz", gz)] {
            deb.extend_from_slice(
                format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", name, 0, 0, 0, 100644, body.len())
                    .as_bytes(),
            );
            deb.extend_from_slice(&body);
            if body.len() % 2 == 1 {
                deb.push(b'\n');
            }
        }
        deb
    }

    #[test]
    fn version_from_the_control_file() {
        assert_eq!(version_in_deb(&deb_with_version("2.18-9")).as_deref(), Some("2.18-9"));
        assert_eq!(version_in_deb(b"not a package"), None);
        assert_eq!(version_in_deb(b"!<arch>\n"), None);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dvr_pkg.deb");
        std::fs::write(&p, deb_with_version("2.20-1")).unwrap();
        assert_eq!(package_version(&p.to_string_lossy()).as_deref(), Some("2.20-1"));
        let named = dir.path().join("dvr_2.18-9_pkg.deb");
        std::fs::write(&named, deb_with_version("2.20-1")).unwrap();
        assert_eq!(
            package_version(&named.to_string_lossy()).as_deref(),
            Some("2.18-9"),
            "the file name wins"
        );
    }
}
