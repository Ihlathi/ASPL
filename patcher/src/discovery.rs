use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use crate::{InstallInfo, validate_install};

pub use crate::InstallInfo as DiscoveredInstall;

/// Searches the standard installation locations for the current operating system.
pub fn discover_installations() -> Vec<DiscoveredInstall> {
    let mut installs = discover_in_roots(&default_roots());
    if cfg!(target_os = "macos") {
        installs.retain(|install| is_app_bundle(&install.path));
    }
    installs
}

/// Checks each supplied root and searches up to two levels below it for
/// AdvantageScope-named candidates. Returns unique installs in canonical path order.
pub fn discover_in_roots(roots: &[PathBuf]) -> Vec<DiscoveredInstall> {
    let mut installs = BTreeMap::new();
    for root in roots {
        if let Ok(install) = validate_install(root) {
            installs.insert(install.path.clone(), install);
        } else if !is_app_bundle(root) {
            scan_children(root, 2, &mut installs);
        }
    }
    installs.into_values().collect()
}

fn scan_children(root: &Path, depth: usize, installs: &mut BTreeMap<PathBuf, InstallInfo>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() && !file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name();
        let prefix = b"AdvantageScope";
        if name
            .as_encoded_bytes()
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            && let Ok(install) = validate_install(&path)
        {
            installs.insert(install.path.clone(), install);
        } else if depth > 1 && file_type.is_dir() && !is_app_bundle(&path) {
            scan_children(&path, depth - 1, installs);
        }
    }
}

fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(target_os = "macos")]
fn default_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = env_path("HOME") {
        roots.push(home.join("Applications"));
        if let Ok(versions) = fs::read_dir(home.join("wpilib")) {
            roots.extend(
                versions
                    .flatten()
                    .map(|version| version.path().join("advantagescope")),
            );
        }
    }
    roots
}

#[cfg(windows)]
fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.extend(env_path("LOCALAPPDATA").map(|local| local.join("Programs")));
    for name in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        roots.extend(env_path(name).map(|programs| programs.join("AdvantageScope")));
    }
    let public = env_path("PUBLIC").unwrap_or_else(|| {
        let mut public = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
        public.push(r"\Users\Public");
        PathBuf::from(public)
    });
    roots.push(public.join("wpilib"));
    roots.extend(env_path("USERPROFILE").map(|home| home.join("wpilib")));
    roots
}

#[cfg(target_os = "linux")]
fn default_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/opt"),
        PathBuf::from("/opt/AdvantageScope"),
        PathBuf::from("/usr/lib/AdvantageScope"),
    ];
    if let Some(home) = env_path("HOME") {
        roots.push(home.join(".local/share/AdvantageScope"));
        roots.push(home.join(".local/opt/AdvantageScope"));
        roots.push(home.join(".local/share/wpilib"));
        roots.push(home.join("wpilib"));
    }
    roots.extend(env_path("XDG_DATA_HOME").map(|data| data.join("wpilib")));
    roots
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn default_roots() -> Vec<PathBuf> {
    Vec::new()
}
