use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::fuses::has_fuse_sentinel;

const MAC_BINARY: &str =
    "Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework";

/// The canonical path and archive state of an AdvantageScope installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallInfo {
    pub path: PathBuf,
    pub already_patched: bool,
}

/// Checks the installation layout and archive without modifying any files.
///
/// `already_patched` is true when `_app.asar` is present and `app.asar` is absent.
pub fn validate_install(path: &Path) -> io::Result<InstallInfo> {
    let layout = Layout::resolve(path)?;
    let resources = layout.root.join(layout.resources);
    let already_patched = match require_type(&resources.join("app.asar"), false) {
        Ok(()) => false,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            require_type(&resources.join("_app.asar"), false)?;
            true
        }
        Err(error) => return Err(error),
    };
    Ok(InstallInfo {
        path: layout.root,
        already_patched,
    })
}

pub(crate) struct Layout {
    pub root: PathBuf,
    pub binary: PathBuf,
    pub resources: &'static str,
    pub platform: Platform,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    Mac,
    Directory,
}

impl Layout {
    pub fn resolve(path: &Path) -> io::Result<Self> {
        let root = path.canonicalize()?;
        require_type(&root, true)?;

        let (platform, resources, binary) = if root
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
        {
            (Platform::Mac, "Contents/Resources", MAC_BINARY.into())
        } else {
            (Platform::Directory, "resources", directory_binary(&root)?)
        };

        for path in [Path::new(resources), binary.as_path()] {
            let mut entry = root.clone();
            for component in path.parent().into_iter().flat_map(Path::components) {
                entry.push(component);
                require_type(&entry, true)?;
            }
            require_type(&root.join(path), path == Path::new(resources))?;
        }

        Ok(Self {
            root,
            platform,
            resources,
            binary,
        })
    }
}

fn require_type(path: &Path, directory: bool) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    let matches = if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    };
    #[cfg(windows)]
    let matches = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

        matches && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    };
    if matches {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "expected a {} at {}",
            if directory {
                "directory"
            } else {
                "regular file"
            },
            path.display()
        ),
    ))
}

fn directory_binary(root: &Path) -> io::Result<PathBuf> {
    for name in [
        "AdvantageScope.exe",
        "AdvantageScope (WPILib).exe",
        "advantagescope",
        "advantagescope-wpilib",
        "electron",
    ] {
        match fs::symlink_metadata(root.join(name)) {
            Ok(_) => return Ok(name.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    let mut binary = None;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if entry.metadata()?.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        if has_fuse_sentinel(&fs::read(entry.path())?)
            && binary.replace(entry.file_name()).is_some()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("multiple Electron binaries in {}", root.display()),
            ));
        }
    }
    binary.map(PathBuf::from).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no AdvantageScope or Electron binary in {}", root.display()),
        )
    })
}
