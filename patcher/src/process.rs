use std::io;

/// What the caller should do when preparing to patch an installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessStatus {
    NotRunning,
    BlockPatching,
    WarnRestart,
}

/// Checks the visible processes for an AdvantageScope main executable.
pub fn is_advantagescope_running() -> io::Result<bool> {
    is_running(Platform::CURRENT)
}

/// Returns [`ProcessStatus::BlockPatching`] on Windows or
/// [`ProcessStatus::WarnRestart`] on macOS and Linux when AdvantageScope is running.
/// An enumeration failure is returned as an error.
pub fn check_running_policy() -> io::Result<ProcessStatus> {
    is_advantagescope_running().map(|running| Platform::CURRENT.policy(running))
}

#[derive(Clone, Copy)]
enum Platform {
    Windows,
    Mac,
    Linux,
}

impl Platform {
    const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Linux
    };

    fn matches(self, executable: &str) -> bool {
        match self {
            Self::Windows => {
                let name = executable.rsplit(['/', '\\']).next().unwrap_or_default();
                ["AdvantageScope.exe", "AdvantageScope (WPILib).exe"]
                    .iter()
                    .any(|expected| name.eq_ignore_ascii_case(expected))
            }
            Self::Mac => executable.rsplit('/').next() == Some("AdvantageScope"),
            Self::Linux => matches!(
                executable.rsplit('/').next(),
                Some("advantagescope" | "advantagescope-wpilib")
            ),
        }
    }

    fn policy(self, running: bool) -> ProcessStatus {
        match (self, running) {
            (_, false) => ProcessStatus::NotRunning,
            (Self::Windows, true) => ProcessStatus::BlockPatching,
            (Self::Mac | Self::Linux, true) => ProcessStatus::WarnRestart,
        }
    }
}

#[cfg(target_os = "macos")]
fn is_running(platform: Platform) -> io::Result<bool> {
    use std::ffi::{c_int, c_void};

    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_listallpids(buffer: *mut c_void, buffer_size: c_int) -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffer_size: u32) -> c_int;
    }

    let mut pids = vec![0 as c_int; 1024];
    let count = loop {
        let buffer_size =
            c_int::try_from(std::mem::size_of_val(pids.as_slice())).map_err(io::Error::other)?;
        // SAFETY: The pointer is aligned and writable for buffer_size bytes.
        let count = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), buffer_size) };
        if count <= 0 {
            return Err(io::Error::last_os_error());
        }
        if (count as usize) < pids.len() {
            break count as usize;
        }
        pids.resize(pids.len() * 2, 0);
    };

    const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;
    let mut path = [0u8; PROC_PIDPATHINFO_MAXSIZE];
    for &pid in &pids[..count] {
        // SAFETY: The buffer is writable for the size passed to proc_pidpath.
        let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        if length > 0 && platform.matches(&String::from_utf8_lossy(&path[..length as usize])) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn is_running(platform: Platform) -> io::Result<bool> {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SystemRoot is unavailable"))?;
    let output = Command::new(system_root.join(r"System32\tasklist.exe"))
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!(
            "tasklist exited with {}: {}",
            output.status,
            stderr.trim()
        )));
    }
    Ok(tasklist_has_match(
        &String::from_utf8_lossy(&output.stdout),
        platform,
    ))
}

#[cfg(any(windows, test))]
fn tasklist_has_match(stdout: &str, platform: Platform) -> bool {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix('"')?.split_once("\","))
        .any(|(name, _)| platform.matches(name))
}

#[cfg(target_os = "linux")]
fn is_running(platform: Platform) -> io::Result<bool> {
    use std::fs;

    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        if !entry
            .file_name()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        match fs::read_link(entry.path().join("exe")) {
            Ok(executable) if platform.matches(&executable.to_string_lossy()) => return Ok(true),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn is_running(_: Platform) -> io::Result<bool> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "AdvantageScope process detection is unavailable on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::{Platform, ProcessStatus, tasklist_has_match};

    #[test]
    fn matches_main_process_names_and_paths() {
        for (platform, name) in [
            (Platform::Windows, "AdvantageScope.exe"),
            (Platform::Windows, "ADVANTAGESCOPE.EXE"),
            (Platform::Windows, "AdvantageScope (WPILib).exe"),
            (
                Platform::Windows,
                r"C:\Program Files\AdvantageScope\AdvantageScope.exe",
            ),
            (Platform::Mac, "AdvantageScope"),
            (
                Platform::Mac,
                "/Applications/AdvantageScope.app/Contents/MacOS/AdvantageScope",
            ),
            (
                Platform::Mac,
                "/Applications/AdvantageScope (WPILib).app/Contents/MacOS/AdvantageScope",
            ),
            (Platform::Linux, "advantagescope"),
            (Platform::Linux, "/opt/AdvantageScope/advantagescope"),
            (Platform::Linux, "advantagescope-wpilib"),
        ] {
            assert!(platform.matches(name), "{name}");
        }
    }

    #[test]
    fn ignores_helpers_patcher_and_unrelated_executables() {
        for platform in [Platform::Windows, Platform::Mac, Platform::Linux] {
            for name in [
                "aspl-patcher",
                "aspl-patcher.exe",
                "AdvantageScope-Helper",
                "AdvantageScope-Helper.exe",
                "advantagescope-helper",
                "/Applications/AdvantageScope.app/Contents/Frameworks/AdvantageScope Helper.app/Contents/MacOS/AdvantageScope Helper",
                "some-other-process",
                "patcher --target AdvantageScope.exe",
                "AdvantageScope.exe.old",
            ] {
                assert!(!platform.matches(name), "{name}");
            }
        }
        assert!(!Platform::Windows.matches("AdvantageScope"));
        assert!(!Platform::Mac.matches("advantagescope"));
        assert!(!Platform::Linux.matches("AdvantageScope.exe"));
    }

    #[test]
    fn tasklist_reads_only_the_image_name_column() {
        assert!(tasklist_has_match(
            "\"aspl-patcher.exe\",\"3\"\r\n\"AdvantageScope (WPILib).exe\",\"4\"\r\n",
            Platform::Windows,
        ));
        assert!(!tasklist_has_match(
            "\"aspl-patcher.exe\",\"AdvantageScope.exe\"\r\n",
            Platform::Windows,
        ));
    }

    #[test]
    fn selects_the_policy_for_each_platform() {
        for (platform, running_policy) in [
            (Platform::Windows, ProcessStatus::BlockPatching),
            (Platform::Mac, ProcessStatus::WarnRestart),
            (Platform::Linux, ProcessStatus::WarnRestart),
        ] {
            assert_eq!(platform.policy(false), ProcessStatus::NotRunning);
            assert_eq!(platform.policy(true), running_policy);
        }
    }
}
