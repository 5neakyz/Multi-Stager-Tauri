//! Text markers printed by the unit (doc 02 §5–§7).
//!
//! Matching is case-sensitive, like the Python app, except the download prompt.

/// Drawn by the unit when it is at its main menu. Used by the liveness check.
pub const MAIN_MENU: &str = "Main Menu";

/// Download screen prompt (`Firmware or Config via 1K Xmodem:` — some firmware
/// prints a double space, so we only match the tail). Compared lower-case.
pub const DOWNLOAD_PROMPT_LOWER: &[u8] = b"xmodem:";

pub const INSTALL_FAILED: &str = "install failed";
pub const ABORT: &str = "Abort";
pub const HELLO: &str = "Hello";
pub const DEBUG_ON_PORTA: &str = "Debug on PORTA";
pub const CTRL_X_PROMPT: &str = "Ctrl X";

/// Result of looking at the post-transfer output once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallVerdict {
    /// The unit reported a failure.
    Failed(&'static str),
    /// The unit rebooted (or came back) — install accepted.
    Passed(&'static str),
    /// ML30 3.17: the unit waits for `Ctrl X` (or 10 s) to install.
    NeedsCtrlX,
    /// Nothing decisive yet.
    Pending,
}

/// Evaluate the post-transfer text. Order matters (doc 02 §7): `Hello` must be
/// checked before `Ctrl X`, because the prompt text stays on screen after we
/// confirm.
pub fn evaluate_install(text: &str) -> InstallVerdict {
    if text.contains(INSTALL_FAILED) {
        return InstallVerdict::Failed("install failed");
    }
    if text.contains(ABORT) {
        return InstallVerdict::Failed("install aborted");
    }
    if text.contains(HELLO) {
        return InstallVerdict::Passed("unit replied with Hello");
    }
    if text.contains(DEBUG_ON_PORTA) {
        return InstallVerdict::Passed("unit back to life (Debug on PORTA)");
    }
    if text.contains(CTRL_X_PROMPT) {
        return InstallVerdict::NeedsCtrlX;
    }
    InstallVerdict::Pending
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_wins_over_ctrl_x_prompt() {
        let text = "10 secs to press 'Esc' ... 'Ctrl X' to stop waiting...\nCRC OK Hello from MTU4";
        assert_eq!(
            evaluate_install(text),
            InstallVerdict::Passed("unit replied with Hello")
        );
    }

    #[test]
    fn failure_wins_over_everything() {
        assert!(matches!(
            evaluate_install("Hello ... install failed"),
            InstallVerdict::Failed(_)
        ));
        assert!(matches!(
            evaluate_install("Abort"),
            InstallVerdict::Failed(_)
        ));
    }

    #[test]
    fn ctrl_x_and_pending() {
        assert_eq!(
            evaluate_install("'Ctrl X' to stop"),
            InstallVerdict::NeedsCtrlX
        );
        assert_eq!(
            evaluate_install("PI: New firmware"),
            InstallVerdict::Pending
        );
    }
}
