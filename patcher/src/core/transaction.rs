use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use super::{
    bundle,
    codesign::{AdHocSigner, Signer},
    fuses::{FuseError, disable_asar_fuses},
    layout::{Layout, Platform},
    loader_assets,
};

/// Applies the embedded ASPL loader to the supplied installation.
pub fn patch(root: impl AsRef<Path>) -> Result<PatchOutcome, PatchError> {
    patch_with_signer(root, &AdHocSigner)
}

/// Applies the loader, using the supplied signer for a staged macOS bundle.
pub fn patch_with_signer(
    root: impl AsRef<Path>,
    signer: &dyn Signer,
) -> Result<PatchOutcome, PatchError> {
    run(root.as_ref(), signer, |path, contents| {
        fs::write(path, contents)
    })
}

/// A committed patch. A cleanup failure leaves the workspace for manual removal.
#[derive(Debug)]
pub struct PatchOutcome {
    pub cleanup_warning: Option<IoFailure>,
}

/// A patch that did not commit, with the state of recovery.
#[derive(Debug)]
pub struct PatchError {
    pub cause: Box<PatchFailure>,
    pub rollback: Rollback,
}

#[derive(Debug)]
pub enum PatchFailure {
    Io(IoFailure),
    Fuses { path: PathBuf, source: FuseError },
}

#[derive(Debug)]
pub enum Rollback {
    Unneeded,
    Restored,
    Incomplete {
        workspace: PathBuf,
        failures: Vec<IoFailure>,
    },
}

#[derive(Debug)]
pub struct IoFailure {
    pub operation: &'static str,
    pub path: PathBuf,
    pub destination: Option<PathBuf>,
    pub source: io::Error,
}

impl IoFailure {
    fn new(operation: &'static str, path: &Path, source: io::Error) -> Self {
        Self {
            operation,
            path: path.to_owned(),
            destination: None,
            source,
        }
    }
}

impl fmt::Display for IoFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.operation, self.path.display())?;
        if let Some(destination) = &self.destination {
            write!(f, " to {}", destination.display())?;
        }
        write!(f, ": {}", self.source)
    }
}

impl Error for IoFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

impl From<IoFailure> for PatchFailure {
    fn from(failure: IoFailure) -> Self {
        Self::Io(failure)
    }
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.cause.as_ref() {
            PatchFailure::Io(failure) => failure.fmt(f)?,
            PatchFailure::Fuses { path, source } => {
                write!(f, "patch fuses in {}: {source}", path.display())?
            }
        }
        match &self.rollback {
            Rollback::Unneeded => Ok(()),
            Rollback::Restored => f.write_str(". Rollback restored the installation"),
            Rollback::Incomplete {
                workspace,
                failures,
            } => {
                write!(f, ". Rollback incomplete in {}", workspace.display())?;
                for failure in failures {
                    write!(f, ". {failure}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for PatchError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self.cause.as_ref() {
            PatchFailure::Io(failure) => Some(failure),
            PatchFailure::Fuses { source, .. } => Some(source),
        }
    }
}

impl From<IoFailure> for PatchError {
    fn from(failure: IoFailure) -> Self {
        Self {
            cause: Box::new(failure.into()),
            rollback: Rollback::Unneeded,
        }
    }
}

fn run(
    root: &Path,
    signer: &dyn Signer,
    mut write_asset: impl FnMut(&Path, &str) -> io::Result<()>,
) -> Result<PatchOutcome, PatchError> {
    let layout = Layout::resolve(root)
        .map_err(|error| IoFailure::new("resolve installation", root, error))?;
    let workspace = match layout.platform {
        Platform::Mac => {
            let mut name = layout
                .root
                .file_name()
                .expect("a .app has a file name")
                .to_owned();
            name.push(".aspl-transaction");
            layout.root.with_file_name(name)
        }
        Platform::Directory => layout.root.join(".aspl-transaction"),
    };
    let workspace_dir = fs::DirBuilder::new();
    #[cfg(unix)]
    let workspace_dir = {
        use std::os::unix::fs::DirBuilderExt;

        let mut workspace_dir = workspace_dir;
        workspace_dir.mode(0o700);
        workspace_dir
    };
    workspace_dir
        .create(&workspace)
        .map_err(|error| IoFailure::new("claim patch workspace", &workspace, error))?;

    let mut journal = Journal::default();
    let result = match layout.platform {
        Platform::Mac => patch_bundle(&layout, &workspace, &mut journal, signer, &mut write_asset),
        Platform::Directory => patch_files(
            &layout,
            &layout.root,
            &workspace,
            &mut journal,
            &mut write_asset,
        ),
    };

    match result {
        Ok(()) => Ok(PatchOutcome {
            cleanup_warning: remove_workspace(&workspace).err(),
        }),
        Err(cause) => {
            let mut failures = journal.rollback();
            if failures.is_empty() {
                failures.extend(remove_workspace(&workspace).err());
            }
            let rollback = if failures.is_empty() {
                Rollback::Restored
            } else {
                Rollback::Incomplete {
                    workspace,
                    failures,
                }
            };
            Err(PatchError {
                cause: Box::new(cause),
                rollback,
            })
        }
    }
}

fn remove_workspace(workspace: &Path) -> Result<(), IoFailure> {
    fs::remove_dir_all(workspace)
        .map_err(|error| IoFailure::new("remove patch workspace", workspace, error))
}

fn patch_bundle(
    layout: &Layout,
    workspace: &Path,
    journal: &mut Journal,
    signer: &dyn Signer,
    write_asset: &mut impl FnMut(&Path, &str) -> io::Result<()>,
) -> Result<(), PatchFailure> {
    let staged = workspace.join(layout.root.file_name().expect("a .app has a file name"));
    bundle::stage(&layout.root, &staged)
        .map_err(|error| IoFailure::new("stage macOS bundle", &layout.root, error))?;
    patch_files(
        layout,
        &staged,
        workspace,
        &mut Journal::default(),
        write_asset,
    )?;
    signer
        .sign(&staged)
        .map_err(|error| IoFailure::new("sign macOS bundle", &staged, error))?;

    publish_bundle(&staged, &layout.root, workspace, journal)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn publish_bundle(
    staged: &Path,
    live: &Path,
    _workspace: &Path,
    _journal: &mut Journal,
) -> Result<(), IoFailure> {
    bundle::swap(staged, live).map_err(|error| {
        let mut failure = IoFailure::new("exchange signed bundle", staged, error);
        failure.destination = Some(live.to_owned());
        failure
    })
}

#[cfg(not(target_os = "macos"))]
fn publish_bundle(
    staged: &Path,
    live: &Path,
    workspace: &Path,
    journal: &mut Journal,
) -> Result<(), IoFailure> {
    journal.move_entry(live, &workspace.join("bundle-backup"))?;
    journal.move_entry(staged, live)
}

fn patch_files(
    layout: &Layout,
    root: &Path,
    workspace: &Path,
    journal: &mut Journal,
    write_asset: &mut impl FnMut(&Path, &str) -> io::Result<()>,
) -> Result<(), PatchFailure> {
    let resources = root.join(layout.resources);
    let archive = resources.join("app.asar");
    let unpacked = resources.join("app.asar.unpacked");
    let saved_archive = resources.join("_app.asar");
    let saved_unpacked = resources.join("_app.asar.unpacked");
    let state = archive_state(&archive, &unpacked, &saved_archive)?;
    let binary = root.join(&layout.binary);
    let mut bytes = fs::read(&binary)
        .map_err(|error| IoFailure::new("read Electron binary", &binary, error))?;
    if disable_asar_fuses(&mut bytes).map_err(|source| PatchFailure::Fuses {
        path: binary.clone(),
        source,
    })? {
        if layout.platform == Platform::Mac {
            fs::write(&binary, bytes)
                .map_err(|error| IoFailure::new("write staged Electron binary", &binary, error))?;
        } else {
            replace_binary(&binary, &bytes, workspace, journal)?;
        }
    }

    if let ArchiveState::Fresh { unpacked_exists } = state {
        journal.back_up(&saved_archive, &workspace.join("asar-backup"))?;
        journal.back_up(&saved_unpacked, &workspace.join("unpacked-backup"))?;
        journal.move_entry(&archive, &saved_archive)?;
        if unpacked_exists {
            journal.move_entry(&unpacked, &saved_unpacked)?;
        }
    }

    let staged_loader = workspace.join("loader-new");
    fs::create_dir(&staged_loader)
        .map_err(|error| IoFailure::new("create loader directory", &staged_loader, error))?;
    for (name, contents) in loader_assets::FILES {
        let path = staged_loader.join(name);
        write_asset(&path, contents)
            .map_err(|error| IoFailure::new("write loader asset", &path, error))?;
    }
    let loader = resources.join("app");
    journal.back_up(&loader, &workspace.join("loader-backup"))?;
    journal.move_entry(&staged_loader, &loader)?;
    Ok(())
}

fn replace_binary(
    binary: &Path,
    bytes: &[u8],
    workspace: &Path,
    journal: &mut Journal,
) -> Result<(), IoFailure> {
    let staged = workspace.join("fuses-new");
    fs::write(&staged, bytes)
        .map_err(|error| IoFailure::new("write patched binary", &staged, error))?;
    let permissions = fs::metadata(binary)
        .map_err(|error| IoFailure::new("read binary permissions", binary, error))?
        .permissions();
    fs::set_permissions(&staged, permissions)
        .map_err(|error| IoFailure::new("set binary permissions", &staged, error))?;
    journal.move_entry(binary, &workspace.join("fuses-backup"))?;
    journal.move_entry(&staged, binary)
}

enum ArchiveState {
    Fresh { unpacked_exists: bool },
    Patched,
}

fn archive_state(archive: &Path, unpacked: &Path, saved: &Path) -> Result<ArchiveState, IoFailure> {
    if entry_has_type(archive, false)? {
        return Ok(ArchiveState::Fresh {
            unpacked_exists: entry_has_type(unpacked, true)?,
        });
    }
    if entry_has_type(saved, false)? {
        return Ok(ArchiveState::Patched);
    }
    Err(IoFailure::new(
        "locate app.asar or _app.asar in",
        archive.parent().expect("archive has a resources directory"),
        io::Error::new(io::ErrorKind::NotFound, "both archives are missing"),
    ))
}

fn entry_has_type(path: &Path, directory: bool) -> Result<bool, IoFailure> {
    match metadata_if_exists(path).map_err(|error| IoFailure::new("inspect", path, error))? {
        None => Ok(false),
        Some(metadata)
            if if directory {
                metadata.is_dir()
            } else {
                metadata.is_file()
            } =>
        {
            Ok(true)
        }
        Some(_) => Err(IoFailure::new(
            "validate archive entry",
            path,
            io::Error::new(
                io::ErrorKind::InvalidData,
                if directory {
                    "expected a directory"
                } else {
                    "expected a regular file"
                },
            ),
        )),
    }
}

fn metadata_if_exists(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[derive(Default)]
struct Journal {
    undo: Vec<(PathBuf, PathBuf)>,
}

impl Journal {
    fn back_up(&mut self, from: &Path, to: &Path) -> Result<(), IoFailure> {
        if metadata_if_exists(from)
            .map_err(|error| IoFailure::new("inspect backup source", from, error))?
            .is_some()
        {
            self.move_entry(from, to)?;
        }
        Ok(())
    }

    fn move_entry(&mut self, from: &Path, to: &Path) -> Result<(), IoFailure> {
        rename("move", from, to)?;
        self.undo.push((to.to_owned(), from.to_owned()));
        Ok(())
    }

    fn rollback(self) -> Vec<IoFailure> {
        self.undo
            .into_iter()
            .rev()
            .filter_map(|(from, to)| rename("restore", &from, &to).err())
            .collect()
    }
}

fn rename(operation: &'static str, from: &Path, to: &Path) -> Result<(), IoFailure> {
    let result = metadata_if_exists(to).and_then(|existing| {
        if existing.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination is occupied",
            ));
        }
        fs::rename(from, to)
    });
    result.map_err(|error| {
        let mut failure = IoFailure::new(operation, from, error);
        failure.destination = Some(to.to_owned());
        failure
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Install(PathBuf);

    impl Install {
        fn fresh() -> Self {
            static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
            let root = loop {
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                let root = std::env::temp_dir()
                    .join(format!("aspl-rollback-test-{}-{id}", std::process::id()));
                match fs::create_dir(&root) {
                    Ok(()) => break root,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create test install: {error}"),
                }
            };
            let install = Self(root);
            install.write(
                "AdvantageScope.exe",
                b"entrydL7pKGdnNz796PbbjQWNKmHXBZaB9tsX\x01\x06111111",
            );
            install.write("resources/app.asar", b"current archive");
            install.write("resources/app.asar.unpacked/module.node", b"current module");
            install
        }

        fn write(&self, path: &str, bytes: &[u8]) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
            fn visit(
                root: &Path,
                directory: &Path,
                entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>,
            ) {
                for entry in fs::read_dir(directory).unwrap() {
                    let path = entry.unwrap().path();
                    let contents = path.is_file().then(|| fs::read(&path).unwrap());
                    if contents.is_none() {
                        visit(root, &path, entries);
                    }
                    entries.insert(path.strip_prefix(root).unwrap().to_owned(), contents);
                }
            }

            let mut entries = BTreeMap::new();
            visit(&self.0, &self.0, &mut entries);
            entries
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn mid_write_failure_restores_a_fresh_install_and_an_update() {
        for with_previous_patch in [false, true] {
            let install = Install::fresh();
            if with_previous_patch {
                install.write("resources/_app.asar", b"stale archive");
                install.write("resources/_app.asar.unpacked/module.node", b"stale module");
                install.write("resources/app/previous.js", b"previous loader");
            }
            let before = install.snapshot();

            let mut writes = 0;
            let error = run(&install.0, &AdHocSigner, |path, contents| {
                writes += 1;
                if writes == 2 {
                    fs::write(path, b"partial loader contents")?;
                    return Err(io::Error::other("injected loader write failure"));
                }
                fs::write(path, contents)
            })
            .unwrap_err();

            assert!(matches!(error.rollback, Rollback::Restored));
            assert!(matches!(error.cause.as_ref(), PatchFailure::Io(failure)
                if failure.operation == "write loader asset"));
            assert_eq!(writes, 2);
            assert_eq!(install.snapshot(), before);
        }
    }

    #[test]
    fn a_failed_undo_keeps_both_archives_available_for_recovery() {
        let install = Install::fresh();
        install.write("resources/_app.asar", b"stale archive");
        let error = run(&install.0, &AdHocSigner, |_, _| {
            install.write("resources/app.asar", b"obstruction");
            Err(io::Error::other(
                "injected failure with an obstructed restore",
            ))
        })
        .unwrap_err();

        let Rollback::Incomplete {
            workspace,
            failures,
        } = error.rollback
        else {
            panic!("expected retained backups after incomplete rollback");
        };
        assert_eq!(failures.len(), 2);
        assert_eq!(
            fs::read(install.0.join("resources/_app.asar")).unwrap(),
            b"current archive"
        );
        assert_eq!(
            fs::read(install.0.join("resources/app.asar")).unwrap(),
            b"obstruction"
        );
        assert_eq!(
            fs::read(workspace.join("asar-backup")).unwrap(),
            b"stale archive"
        );
    }
}
