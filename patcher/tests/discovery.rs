use aspl_patcher::{DiscoveredInstall, discover_in_roots, validate_install};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const MAC_BINARY: &str =
    "Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("aspl-discovery-test-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create {}: {error}", path.display()),
            }
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"fixture").unwrap();
}

fn install(root: &Path, binary: &str, resources: &str, archive: &str) {
    write(&root.join(binary));
    write(&root.join(resources).join(archive));
}

#[test]
fn validates_the_layout_and_prefers_the_current_archive_after_an_update() {
    let temp = TempDir::new();
    let root = temp.0.join("selected copy");
    let archive = root.join("resources/app.asar");
    let saved_archive = root.join("resources/_app.asar");
    install(&root, "advantagescope", "resources", "_app.asar");

    let patched = validate_install(&root).unwrap();
    assert_eq!(patched.path, root.canonicalize().unwrap());
    assert!(patched.already_patched);

    write(&archive);
    assert!(!validate_install(&root).unwrap().already_patched);

    fs::remove_file(&archive).unwrap();
    fs::create_dir(&archive).unwrap();
    assert_eq!(
        validate_install(&root).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );

    fs::remove_dir(&archive).unwrap();
    fs::remove_file(&saved_archive).unwrap();
    assert_eq!(
        validate_install(&root).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn discovers_sorted_bundles_and_directory_installs_across_overlapping_roots() {
    let temp = TempDir::new();
    let root = &temp.0;
    let mac = root.join("AdvantageScope.app");
    let mac_wpilib = root.join("Extras/AdvantageScope (WPILib).app");
    let windows = root.join("Programs/AdvantageScope Beta");
    let selected = root.join("Selected copy");
    let windows_wpilib = root.join("WPILib/2027/advantagescope");
    let linux = root.join("opt/AdvantageScope Dev");
    install(&linux, "advantagescope", "resources", "_app.asar");
    install(
        &windows_wpilib,
        "AdvantageScope (WPILib).exe",
        "resources",
        "app.asar",
    );
    install(&selected, "advantagescope-wpilib", "resources", "app.asar");
    install(&windows, "AdvantageScope.exe", "resources", "app.asar");
    install(&mac_wpilib, MAC_BINARY, "Contents/Resources", "_app.asar");
    install(&mac, MAC_BINARY, "Contents/Resources", "app.asar");

    fs::create_dir(root.join("AdvantageScope Empty.app")).unwrap();
    write(&root.join("AdvantageScope Files/resources/app.asar"));
    write(&root.join("AdvantageScope NoArchive/advantagescope"));
    install(
        &root.join("Unrelated Electron App"),
        "electron",
        "resources",
        "app.asar",
    );
    install(
        &root.join("Other App.app/AdvantageScope Nested.app"),
        MAC_BINARY,
        "Contents/Resources",
        "app.asar",
    );

    let roots = vec![
        linux.clone(),
        root.join("missing root"),
        root.clone(),
        selected.clone(),
        root.join("WPILib"),
        root.join("Extras"),
        root.clone(),
    ];
    let expected = [
        (mac, false),
        (mac_wpilib, true),
        (windows, false),
        (selected, false),
        (windows_wpilib, false),
        (linux, true),
    ]
    .map(|(path, already_patched)| DiscoveredInstall {
        path: path.canonicalize().unwrap(),
        already_patched,
    });
    assert_eq!(discover_in_roots(&roots), expected);
    assert_eq!(
        discover_in_roots(&roots.into_iter().rev().collect::<Vec<_>>()),
        expected
    );
}

#[cfg(unix)]
#[test]
fn follows_install_aliases_and_deduplicates_by_canonical_path() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::new();
    let actual = temp.0.join("actual/Hidden.app");
    let alias = temp.0.join("AdvantageScope Alias.app");
    install(&actual, MAC_BINARY, "Contents/Resources", "app.asar");
    symlink(&actual, &alias).unwrap();
    symlink(&temp.0, temp.0.join("loop")).unwrap();

    let expected = [DiscoveredInstall {
        path: actual.canonicalize().unwrap(),
        already_patched: false,
    }];
    assert_eq!(discover_in_roots(std::slice::from_ref(&temp.0)), expected);
    assert_eq!(
        discover_in_roots(&[temp.0.clone(), alias, actual]),
        expected
    );
}
