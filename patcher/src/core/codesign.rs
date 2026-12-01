use std::{io, path::Path};

/// Signs the staged macOS bundle before it replaces the original installation.
pub trait Signer {
    fn sign(&self, app: &Path) -> io::Result<()>;
}

pub struct AdHocSigner;

impl Signer for AdHocSigner {
    fn sign(&self, app: &Path) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            let output = std::process::Command::new("/usr/bin/codesign")
                .args(["--force", "--deep", "--sign", "-"])
                .arg(app)
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "codesign exited with {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            Ok(())
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = app;
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "ad-hoc code signing requires macOS",
            ))
        }
    }
}
