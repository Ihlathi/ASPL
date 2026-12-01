use aspl_patcher::{PatchFailure, Rollback, Signer, patch, patch_with_signer};
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const MAC_BINARY: &str =
    "Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework";
const SENTINEL: &[u8] = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX";
const ENABLED: &[u8] = b"101111r1";
const DISABLED: &[u8] = b"101100r1";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("aspl-patch-test-{}-{id}", std::process::id()));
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

struct Install {
    temp: TempDir,
    root: PathBuf,
    binary: PathBuf,
    resources: PathBuf,
}

impl Install {
    fn mac() -> Self {
        Self::new("AdvantageScope.app", MAC_BINARY, "Contents/Resources")
    }

    fn directory(binary: &str) -> Self {
        Self::new("AdvantageScope", binary, "resources")
    }

    fn new(name: &str, binary: &str, resources: &str) -> Self {
        let temp = TempDir::new();
        let root = temp.0.join(name);
        let install = Self {
            binary: root.join(binary),
            resources: root.join(resources),
            temp,
            root,
        };
        write(&install.binary, &fuse_binary(ENABLED));
        install.resource("app.asar", b"original archive");
        install.resource("app.asar.unpacked/native.node", b"original unpacked file");
        install
    }

    fn resource(&self, name: &str, bytes: &[u8]) {
        write(&self.resources.join(name), bytes);
    }

    fn read_resource(&self, name: &str) -> Vec<u8> {
        fs::read(self.resources.join(name)).unwrap()
    }

    fn assert_patched(&self, archive: &[u8], unpacked: Option<&[u8]>) {
        assert!(!self.resources.join("app.asar").exists());
        assert!(!self.resources.join("app.asar.unpacked").exists());
        assert_eq!(self.read_resource("_app.asar"), archive);
        match unpacked {
            Some(bytes) => assert_eq!(self.read_resource("_app.asar.unpacked/native.node"), bytes),
            None => assert!(!self.resources.join("_app.asar.unpacked").exists()),
        }
        assert_loader(&self.resources.join("app"));
        assert_eq!(fs::read(&self.binary).unwrap(), fuse_binary(DISABLED));
        assert_eq!(fs::read_dir(&self.temp.0).unwrap().count(), 1);
    }
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn fuse_binary(wire: &[u8]) -> Vec<u8> {
    [b"header", SENTINEL, &[1, 8], wire, b"footer"].concat()
}

fn assert_loader(app: &Path) {
    let assets: [(&str, &[u8]); 6] = [
        ("index.js", include_bytes!("../../loader/index.js")),
        (
            "mod-preload.js",
            include_bytes!("../../loader/mod-preload.js"),
        ),
        ("discovery.js", include_bytes!("../../loader/discovery.js")),
        ("registry.js", include_bytes!("../../loader/registry.js")),
        ("resolver.js", include_bytes!("../../loader/resolver.js")),
        ("package.json", include_bytes!("../../loader/package.json")),
    ];
    for (name, bytes) in assets {
        assert_eq!(fs::read(app.join(name)).unwrap(), bytes, "{name}");
    }
    assert_eq!(fs::read_dir(app).unwrap().count(), assets.len());
}

struct MockSigner {
    fail: bool,
}

const HELPER: &str = "Contents/Frameworks/Helper.app/Contents/MacOS/Helper";
const SIGNATURE: &str = "Contents/_CodeSignature/CodeResources";

impl Signer for MockSigner {
    fn sign(&self, staged_app: &Path) -> io::Result<()> {
        assert_eq!(staged_app.file_name().unwrap(), "AdvantageScope.app");
        assert_eq!(
            fs::read(staged_app.join(MAC_BINARY))?,
            fuse_binary(DISABLED)
        );
        assert_loader(&staged_app.join("Contents/Resources/app"));
        write(&staged_app.join(HELPER), b"re-signed helper");
        write(&staged_app.join(SIGNATURE), b"new signature");
        if self.fail {
            return Err(io::Error::other("simulated signing failure"));
        }
        Ok(())
    }
}

struct UnexpectedSigner;

impl Signer for UnexpectedSigner {
    fn sign(&self, _app: &Path) -> io::Result<()> {
        panic!("directory installs do not require signing")
    }
}

#[test]
fn patches_a_fresh_mac_bundle_and_publishes_signing_changes() {
    let install = Install::mac();
    write(&install.root.join(HELPER), b"original helper");

    patch_with_signer(&install.root, &MockSigner { fail: false }).unwrap();

    install.assert_patched(b"original archive", Some(b"original unpacked file"));
    assert_eq!(
        fs::read(install.root.join(HELPER)).unwrap(),
        b"re-signed helper"
    );
    assert_eq!(
        fs::read(install.root.join(SIGNATURE)).unwrap(),
        b"new signature"
    );
}

#[test]
fn patches_a_fresh_windows_install_without_signing() {
    let install = Install::directory("AdvantageScope.exe");

    patch_with_signer(&install.root, &UnexpectedSigner).unwrap();

    install.assert_patched(b"original archive", Some(b"original unpacked file"));
}

#[test]
fn patches_the_named_linux_binary() {
    let install = Install::directory("advantagescope");

    patch(&install.root).unwrap();

    install.assert_patched(b"original archive", Some(b"original unpacked file"));
}

#[test]
fn finds_an_electron_binary_with_an_alternate_name() {
    let install = Install::directory("custom-electron");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&install.binary, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let unrelated = install.root.join("chrome-sandbox");
    write(&unrelated, b"unrelated");

    patch(&install.root).unwrap();

    install.assert_patched(b"original archive", Some(b"original unpacked file"));
    assert_eq!(fs::read(unrelated).unwrap(), b"unrelated");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&install.binary).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

#[test]
fn refreshes_the_loader_on_an_already_patched_install() {
    let install = Install::directory("AdvantageScope.exe");
    patch(&install.root).unwrap();
    install.resource("app/index.js", b"old loader");
    install.resource("app/obsolete.js", b"obsolete");

    patch(&install.root).unwrap();

    install.assert_patched(b"original archive", Some(b"original unpacked file"));
}

#[test]
fn replaces_the_archives_and_loader_after_an_update() {
    let install = Install::directory("AdvantageScope.exe");
    patch(&install.root).unwrap();
    install.resource("app.asar", b"updated archive");
    install.resource("app.asar.unpacked/native.node", b"updated unpacked file");
    install.resource("_app.asar.unpacked/stale.node", b"obsolete unpacked file");
    install.resource("app/index.js", b"old loader");
    write(&install.binary, &fuse_binary(ENABLED));

    patch(&install.root).unwrap();

    install.assert_patched(b"updated archive", Some(b"updated unpacked file"));
    assert!(
        !install
            .resources
            .join("_app.asar.unpacked/stale.node")
            .exists()
    );
}

#[test]
fn removes_old_unpacked_files_when_an_update_has_none() {
    let install = Install::directory("AdvantageScope.exe");
    patch(&install.root).unwrap();
    install.resource("app.asar", b"updated archive");

    patch(&install.root).unwrap();

    install.assert_patched(b"updated archive", None);
}

#[test]
fn a_signer_that_changes_nested_files_then_fails_leaves_the_install_untouched() {
    let install = Install::mac();
    write(&install.root.join(HELPER), b"original helper");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        "A",
        install.binary.parent().unwrap().with_file_name("Current"),
    )
    .unwrap();
    let before = snapshot(&install.temp.0);

    let error = patch_with_signer(&install.root, &MockSigner { fail: true }).unwrap_err();

    assert!(matches!(error.rollback, Rollback::Restored));
    assert!(
        matches!(error.cause.as_ref(), PatchFailure::Io(failure) if failure.source.kind() == io::ErrorKind::Other)
    );
    assert_eq!(snapshot(&install.temp.0), before);
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Entry> {
    fn visit(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, Entry>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            let value = if kind.is_dir() {
                visit(root, &path, entries);
                Entry::Directory
            } else if kind.is_symlink() {
                Entry::Symlink(fs::read_link(&path).unwrap())
            } else {
                Entry::File(fs::read(&path).unwrap())
            };
            entries.insert(path.strip_prefix(root).unwrap().to_owned(), value);
        }
    }

    let mut entries = BTreeMap::new();
    visit(root, root, &mut entries);
    entries
}

#[cfg(target_os = "macos")]
#[test]
fn ad_hoc_signing_produces_a_valid_bundle_and_framework() {
    use std::{os::unix::fs::symlink, process::Command};

    fn run(command: &mut Command) {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn plist(executable: &str, identifier: &str, package_type: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>{executable}</string>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundlePackageType</key><string>{package_type}</string>
</dict></plist>"#
        )
    }

    let install = Install::mac();
    let source = TempDir::new();
    let main_source = source.0.join("main.c");
    let framework_source = source.0.join("fuses.c");
    write(&main_source, b"int main(void) { return 0; }");
    write(
        &framework_source,
        br#"__attribute__((used)) static const char fuses[] = "dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX\001\010101111r1";"#,
    );

    let main = install.root.join("Contents/MacOS/AdvantageScope");
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    run(Command::new("/usr/bin/clang")
        .arg(&main_source)
        .arg("-o")
        .arg(&main));
    run(Command::new("/usr/bin/clang")
        .arg("-dynamiclib")
        .arg(&framework_source)
        .arg("-o")
        .arg(&install.binary));
    let version = install.binary.parent().unwrap();
    let versions = version.parent().unwrap();
    let framework = versions.parent().unwrap();
    symlink("A", versions.join("Current")).unwrap();
    symlink("Versions/Current/Resources", framework.join("Resources")).unwrap();
    symlink(
        "Versions/Current/Electron Framework",
        framework.join("Electron Framework"),
    )
    .unwrap();
    write(
        &version.join("Resources/Info.plist"),
        plist("Electron Framework", "org.aspl.fixture.framework", "FMWK").as_bytes(),
    );
    write(
        &install.root.join("Contents/Info.plist"),
        plist("AdvantageScope", "org.aspl.fixture", "APPL").as_bytes(),
    );

    patch(&install.root).unwrap();

    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&install.root));
    let bytes = fs::read(&install.binary).unwrap();
    let wire = [SENTINEL, &[1, 8], DISABLED].concat();
    assert!(bytes.windows(wire.len()).any(|window| window == wire));
    assert_eq!(
        fs::read_link(versions.join("Current")).unwrap(),
        Path::new("A")
    );
}
