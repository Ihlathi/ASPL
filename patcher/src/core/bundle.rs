use std::{
    fs, io,
    path::{Component, Path},
};

pub(crate) fn stage(source: &Path, target: &Path) -> io::Result<()> {
    copy_bundle(source, target)?;
    let target = target.canonicalize()?;
    validate_links(&target, &target)
}

#[cfg(target_os = "macos")]
fn copy_bundle(source: &Path, target: &Path) -> io::Result<()> {
    let output = std::process::Command::new("/usr/bin/ditto")
        .args(["--rsrc", "--extattr", "--qtn", "--acl"])
        .env_remove("DITTONORSRC")
        .arg(source)
        .arg(target)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "ditto exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn copy_bundle(source: &Path, target: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        let link = fs::read_link(source)?;
        #[cfg(unix)]
        return std::os::unix::fs::symlink(link, target);
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTypeExt;

            return if file_type.is_symlink_dir() {
                std::os::windows::fs::symlink_dir(link, target)
            } else {
                std::os::windows::fs::symlink_file(link, target)
            };
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unsupported reparse point at {}", source.display()),
            ));
        }
    }

    if file_type.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_bundle(&entry.path(), &target.join(entry.file_name()))?;
        }
        fs::set_permissions(target, metadata.permissions())
    } else if file_type.is_file() {
        fs::copy(source, target)?;
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported bundle entry at {}", source.display()),
        ))
    }
}

fn validate_links(root: &Path, directory: &Path) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_symlink() {
            validate_link(root, directory, &path)?;
        } else if file_type.is_dir() {
            validate_links(root, &path)?;
        }
    }
    Ok(())
}

fn validate_link(root: &Path, directory: &Path, path: &Path) -> io::Result<()> {
    let outside_bundle = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "bundle symlink points outside the staged bundle: {}",
                path.display()
            ),
        )
    };
    let mut resolved = directory.to_owned();
    for component in fs::read_link(path)?.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => resolved = resolved.join(name).canonicalize()?,
            Component::Prefix(_) | Component::RootDir => return Err(outside_bundle()),
        }
        if !resolved.starts_with(root) {
            return Err(outside_bundle());
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn swap(staged: &Path, live: &Path) -> io::Result<()> {
    use std::{
        ffi::{CString, c_char, c_int, c_uint},
        os::unix::ffi::OsStrExt,
    };

    const RENAME_SWAP: c_uint = 0x00000002;

    unsafe extern "C" {
        fn renamex_np(old: *const c_char, new: *const c_char, flags: c_uint) -> c_int;
    }

    let staged = CString::new(staged.as_os_str().as_bytes())?;
    let live = CString::new(live.as_os_str().as_bytes())?;
    // SAFETY: Both path pointers refer to live, NUL-terminated C strings.
    let status = unsafe { renamex_np(staged.as_ptr(), live.as_ptr(), RENAME_SWAP) };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
