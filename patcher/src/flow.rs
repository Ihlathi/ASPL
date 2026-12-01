use std::{io, path::Path};

use aspl_patcher::{
    DiscoveredInstall, IoFailure, PatchError, PatchOutcome, ProcessStatus, Rollback,
};

pub(crate) const APP_TITLE: &str = "ASPL Patcher";
pub(crate) const MANUAL_PROMPT: &str =
    "No AdvantageScope installation was found. Would you like to locate it manually?";
const RESTART_REMINDER: &str = "Please restart AdvantageScope for changes to take effect.";
const ISSUE_URL: &str = "https://github.com/Ihlathi/ASPL/issues";

pub(crate) fn running_policy(status: io::Result<ProcessStatus>) -> Result<bool, String> {
    match status {
        Ok(ProcessStatus::BlockPatching) => Err(
            "AdvantageScope is currently running. Please close AdvantageScope and try again."
                .into(),
        ),
        Ok(ProcessStatus::WarnRestart) => Ok(true),
        Ok(ProcessStatus::NotRunning) => Ok(false),
        Err(error) => Err(format!(
            "Could not check whether AdvantageScope is running. {error}"
        )),
    }
}

pub(crate) enum InstallRoute<'a> {
    Manual,
    Single(&'a DiscoveredInstall),
    Multiple(&'a [DiscoveredInstall]),
}

pub(crate) fn install_route(installs: &[DiscoveredInstall]) -> InstallRoute<'_> {
    match installs {
        [] => InstallRoute::Manual,
        [install] => InstallRoute::Single(install),
        multiple => InstallRoute::Multiple(multiple),
    }
}

pub(crate) fn install_status(install: &DiscoveredInstall) -> &'static str {
    if install.already_patched {
        "Already patched (will update ASPL)"
    } else {
        "Ready to patch"
    }
}

pub(crate) fn invalid_install(path: &Path, error: &io::Error) -> String {
    format!(
        "{} is not a valid AdvantageScope installation. {error}",
        path.display()
    )
}

fn cleanup_message(warning: IoFailure) -> String {
    format!(
        "Cleanup could not remove the patch workspace at {}.",
        warning.path.display()
    )
}

fn error_details(error: PatchError) -> String {
    let mut details = error.to_string();
    if matches!(error.rollback, Rollback::Unneeded) {
        details.push_str(". Rollback was not needed");
    }
    details.push('.');
    details
}

pub(crate) struct PatchReport {
    pub(crate) path: String,
    pub(crate) result: Result<Option<String>, String>,
}

impl PatchReport {
    pub(crate) fn new(path: &Path, outcome: Result<PatchOutcome, PatchError>) -> Self {
        Self {
            path: path.display().to_string(),
            result: outcome
                .map(|success| success.cleanup_warning.map(cleanup_message))
                .map_err(error_details),
        }
    }

    pub(crate) fn dialog_message(&self, needs_restart: bool) -> String {
        match &self.result {
            Ok(cleanup_warning) => {
                let mut message = vec!["AdvantageScope was successfully patched."];
                message.extend(restart_reminder(needs_restart));
                message.extend(cleanup_warning.as_deref());
                message.join("\n\n")
            }
            Err(details) => format!(
                "Could not patch AdvantageScope at {}.\n\n{details}\n\nReport this issue on GitHub.\n{ISSUE_URL}",
                self.path
            ),
        }
    }
}

pub(crate) fn restart_reminder(needs_restart: bool) -> Option<&'static str> {
    needs_restart.then_some(RESTART_REMINDER)
}

pub(crate) struct BatchSummary<'a> {
    pub(crate) succeeded: Vec<&'a PatchReport>,
    pub(crate) failed: Vec<&'a PatchReport>,
    pub(crate) restart: Option<&'static str>,
    pub(crate) issue_url: Option<&'static str>,
}

pub(crate) fn batch_summary(reports: &[PatchReport], needs_restart: bool) -> BatchSummary<'_> {
    let (succeeded, failed): (Vec<_>, Vec<_>) =
        reports.iter().partition(|report| report.result.is_ok());
    BatchSummary {
        succeeded,
        issue_url: (!failed.is_empty()).then_some(ISSUE_URL),
        failed,
        restart: restart_reminder(needs_restart),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aspl_patcher::PatchFailure;

    fn install(path: &str, already_patched: bool) -> DiscoveredInstall {
        DiscoveredInstall {
            path: path.into(),
            already_patched,
        }
    }

    fn io_failure(operation: &'static str, path: &str) -> IoFailure {
        IoFailure {
            operation,
            path: path.into(),
            destination: None,
            source: io::Error::new(io::ErrorKind::PermissionDenied, "permission denied"),
        }
    }

    fn failed_patch(rollback: Rollback) -> PatchReport {
        PatchReport::new(
            Path::new("AdvantageScope beta"),
            Err(PatchError {
                cause: Box::new(PatchFailure::Io(io_failure("stage archive", "app.asar"))),
                rollback,
            }),
        )
    }

    #[test]
    fn running_advantagescope_blocks_on_windows_and_requires_restart_elsewhere() {
        assert_eq!(
            running_policy(Ok(ProcessStatus::BlockPatching)).unwrap_err(),
            "AdvantageScope is currently running. Please close AdvantageScope and try again."
        );
        assert!(running_policy(Ok(ProcessStatus::WarnRestart)).unwrap());
        assert!(!running_policy(Ok(ProcessStatus::NotRunning)).unwrap());
        let failure = io::Error::other("process enumeration denied");
        assert!(
            running_policy(Err(failure))
                .unwrap_err()
                .contains("process enumeration denied")
        );
    }

    #[test]
    fn discovery_routes_to_picker_single_patch_or_selector() {
        let installs = [
            install("AdvantageScope stable", false),
            install("AdvantageScope beta", true),
        ];
        assert!(matches!(install_route(&[]), InstallRoute::Manual));
        assert!(matches!(
            install_route(&installs[..1]),
            InstallRoute::Single(install) if install.path == Path::new("AdvantageScope stable")
        ));
        assert!(matches!(
            install_route(&installs),
            InstallRoute::Multiple(installs) if installs.len() == 2
        ));
        assert_eq!(install_status(&installs[0]), "Ready to patch");
        assert_eq!(
            install_status(&installs[1]),
            "Already patched (will update ASPL)"
        );
    }

    #[test]
    fn invalid_manual_selection_explains_which_path_failed_validation() {
        let message = invalid_install(
            Path::new("Downloads"),
            &io::Error::other("no AdvantageScope or Electron binary"),
        );
        assert!(message.contains("Downloads is not a valid AdvantageScope installation"));
        assert!(message.contains("no AdvantageScope or Electron binary"));
    }

    #[test]
    fn success_explains_restart_and_leftover_workspace_when_applicable() {
        let path = Path::new("AdvantageScope stable");
        let clean = PatchReport::new(
            path,
            Ok(PatchOutcome {
                cleanup_warning: None,
            }),
        );
        assert_eq!(
            clean.dialog_message(false),
            "AdvantageScope was successfully patched."
        );
        assert_eq!(
            clean.dialog_message(true),
            "AdvantageScope was successfully patched.\n\nPlease restart AdvantageScope for changes to take effect."
        );

        let leftover = PatchReport::new(
            path,
            Ok(PatchOutcome {
                cleanup_warning: Some(io_failure(
                    "remove patch workspace",
                    "AdvantageScope stable/.aspl-transaction",
                )),
            }),
        );
        assert_eq!(
            leftover.dialog_message(true),
            "AdvantageScope was successfully patched.\n\nPlease restart AdvantageScope for changes to take effect.\n\nCleanup could not remove the patch workspace at AdvantageScope stable/.aspl-transaction."
        );
    }

    #[test]
    fn failure_shows_cause_recovery_and_issue_tracker() {
        for (rollback, status) in [
            (Rollback::Unneeded, "Rollback was not needed"),
            (Rollback::Restored, "Rollback restored the installation"),
            (
                Rollback::Incomplete {
                    workspace: "recovery/.aspl-transaction".into(),
                    failures: vec![io_failure("restore original", "_app.asar")],
                },
                "Rollback incomplete in recovery/.aspl-transaction. restore original _app.asar: permission denied",
            ),
        ] {
            let message = failed_patch(rollback).dialog_message(true);
            assert!(message.contains("Could not patch AdvantageScope at AdvantageScope beta"));
            assert!(message.contains("stage archive app.asar: permission denied"));
            assert!(message.contains(status));
            assert!(message.contains("https://github.com/Ihlathi/ASPL/issues"));
            assert!(!message.contains("Please restart AdvantageScope"));
        }
    }

    #[test]
    fn mixed_batch_groups_results_and_shows_restart_and_issue_tracker() {
        let reports = [
            failed_patch(Rollback::Restored),
            PatchReport::new(
                Path::new("AdvantageScope stable"),
                Ok(PatchOutcome {
                    cleanup_warning: Some(io_failure("remove patch workspace", "leftovers")),
                }),
            ),
        ];
        let summary = batch_summary(&reports, true);
        assert_eq!(summary.succeeded.len(), 1);
        assert_eq!(summary.succeeded[0].path, "AdvantageScope stable");
        assert!(
            summary.succeeded[0]
                .result
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .contains("leftovers")
        );
        assert_eq!(summary.failed.len(), 1);
        assert_eq!(summary.failed[0].path, "AdvantageScope beta");
        assert!(
            summary.failed[0]
                .result
                .as_ref()
                .unwrap_err()
                .contains("Rollback restored")
        );
        assert_eq!(
            summary.restart,
            Some("Please restart AdvantageScope for changes to take effect.")
        );
        assert_eq!(
            summary.issue_url,
            Some("https://github.com/Ihlathi/ASPL/issues")
        );

        let successful_batch = batch_summary(&reports[1..], false);
        assert!(successful_batch.failed.is_empty());
        assert_eq!(successful_batch.restart, None);
        assert_eq!(successful_batch.issue_url, None);
    }
}
