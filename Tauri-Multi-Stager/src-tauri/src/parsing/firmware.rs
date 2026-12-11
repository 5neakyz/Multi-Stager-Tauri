//! Expected firmware version from a firmware file name (doc 02 §9).
//!
//! Python: `(?<!\d)(\d+(?:\.\d+){2,})(?!\d)` on the basename. The `regex` crate
//! has no look-around, but leftmost-first + greedy `[0-9]+` already guarantees
//! both boundaries: a match always starts at the first digit of a run (a start
//! mid-run could only succeed if the run start also succeeds) and ends at the
//! last digit of a run. So the plain pattern is equivalent; the tests pin it.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+(?:\.[0-9]+){2,}").unwrap());

pub fn expected_version_from_name(file_name: &str) -> Option<String> {
    VERSION.find(file_name).map(|m| m.as_str().to_string())
}

pub fn expected_version(path: &str) -> Option<String> {
    let name = Path::new(path).file_name()?.to_string_lossy().into_owned();
    expected_version_from_name(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_example() {
        assert_eq!(
            expected_version_from_name("SG14_V_24.5.2.1.M1_DF81.bin").as_deref(),
            Some("24.5.2.1")
        );
    }

    #[test]
    fn boundaries_match_python() {
        assert_eq!(
            expected_version_from_name("fw3.90.2.bin").as_deref(),
            Some("3.90.2")
        );
        assert_eq!(
            expected_version_from_name("SG14.1.2_x").as_deref(),
            Some("14.1.2")
        );
        assert_eq!(expected_version_from_name("firmware-v1.bin"), None);
        assert_eq!(expected_version_from_name("v1.2"), None);
        assert_eq!(
            expected_version("C:\\fw\\3.17.5\\MTU4_3.90.2.bin").as_deref(),
            Some("3.90.2"),
            "only the basename is used"
        );
    }
}
