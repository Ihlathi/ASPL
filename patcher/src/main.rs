#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod flow;
mod selector;

use std::path::PathBuf;

use aspl_patcher::{
    InstallInfo, check_running_policy, discover_installations, patch, validate_install,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use flow::{APP_TITLE, InstallRoute, MANUAL_PROMPT, PatchReport};

fn main() {
    let needs_restart = match flow::running_policy(check_running_policy()) {
        Ok(needs_restart) => needs_restart,
        Err(message) => {
            show_message(MessageLevel::Error, &message);
            return;
        }
    };

    match flow::install_route(&discover_installations()) {
        InstallRoute::Manual => {
            if let Some(install) = locate_install() {
                patch_single(&install, needs_restart);
            }
        }
        InstallRoute::Single(install) => patch_single(install, needs_restart),
        InstallRoute::Multiple(installs) => {
            if let Err(error) = selector::run(installs, needs_restart) {
                show_message(
                    MessageLevel::Error,
                    &format!("Could not open the installation selector. {error}"),
                );
            }
        }
    }
}

fn locate_install() -> Option<InstallInfo> {
    let choice = MessageDialog::new()
        .set_title(APP_TITLE)
        .set_level(MessageLevel::Info)
        .set_description(MANUAL_PROMPT)
        .set_buttons(MessageButtons::OkCancel)
        .show();
    if choice != MessageDialogResult::Ok {
        return None;
    }

    let path = pick_install()?;
    match validate_install(&path) {
        Ok(install) => Some(install),
        Err(error) => {
            show_message(MessageLevel::Error, &flow::invalid_install(&path, &error));
            None
        }
    }
}

fn pick_install() -> Option<PathBuf> {
    let picker = FileDialog::new().set_title("Locate AdvantageScope");

    #[cfg(target_os = "macos")]
    return picker
        .add_filter("Application bundles", &["app"])
        .pick_file();

    #[cfg(not(target_os = "macos"))]
    return picker.pick_folder();
}

fn patch_single(install: &InstallInfo, needs_restart: bool) {
    let report = PatchReport::new(&install.path, patch(&install.path));
    let level = if report.result.is_ok() {
        MessageLevel::Info
    } else {
        MessageLevel::Error
    };
    show_message(level, &report.dialog_message(needs_restart));
}

fn show_message(level: MessageLevel, description: &str) {
    // rfd passes the description to Zenity as markup.
    #[cfg(target_os = "linux")]
    let description = description
        .replace('\\', "\\\\")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    MessageDialog::new()
        .set_title(APP_TITLE)
        .set_level(level)
        .set_description(description)
        .show();
}
