//! Packaging validation tests for Arch PKGBUILD and macOS Quire.app bundle (NFR-3).

use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn test_arch_pkgbuild_structure() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let pkgbuild_path = repo_root.join("packaging/arch/PKGBUILD");

    assert!(pkgbuild_path.exists(), "packaging/arch/PKGBUILD must exist");
    let content = std::fs::read_to_string(&pkgbuild_path).expect("read PKGBUILD");

    assert!(content.contains("pkgname=quire"));
    assert!(content.contains("arch=('x86_64')"));
    assert!(content.contains("depends=('webkit2gtk-4.1' 'gtk3')"));
    assert!(content.contains("makedepends=('cargo' 'rust')"));
    assert!(content.contains("SQLX_OFFLINE=true"));
    assert!(content.contains("cargo build --release"));
    assert!(content.contains("install -Dm755"));
    assert!(content.contains("$pkgdir/usr/bin/quire"));
}

#[test]
fn test_macos_info_plist_structure() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let plist_path = repo_root.join("packaging/macos/Info.plist");

    assert!(plist_path.exists(), "packaging/macos/Info.plist must exist");
    let content = std::fs::read_to_string(&plist_path).expect("read Info.plist");

    assert!(content.contains("<key>CFBundleExecutable</key>"));
    assert!(content.contains("<string>quire</string>"));
    assert!(content.contains("<key>CFBundleIdentifier</key>"));
    assert!(content.contains("<string>app.quire.desktop</string>"));
    assert!(content.contains("<key>CFBundleName</key>"));
    assert!(content.contains("<string>Quire</string>"));
    assert!(content.contains("<key>CFBundlePackageType</key>"));
    assert!(content.contains("<string>APPL</string>"));
}

#[test]
fn test_macos_bundle_script_permissions_and_structure() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let script_path = repo_root.join("packaging/macos/bundle.sh");

    assert!(script_path.exists(), "packaging/macos/bundle.sh must exist");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(&script_path).expect("metadata");
        let mode = metadata.permissions().mode();
        assert!(
            mode & 0o111 != 0,
            "packaging/macos/bundle.sh must be executable"
        );
    }

    let content = std::fs::read_to_string(&script_path).expect("read bundle.sh");
    assert!(content.starts_with("#!/usr/bin/env bash"));
    assert!(content.contains("SQLX_OFFLINE=true"));
    assert!(content.contains("Quire.app"));
    assert!(content.contains("Contents/MacOS"));
    assert!(content.contains("Contents/Info.plist"));
}

#[test]
fn test_macos_bundle_script_creates_app_bundle() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let script_path = repo_root.join("packaging/macos/bundle.sh");
    let out_dir = TempDir::new().expect("bundle out dir");

    // Ensure a release binary exists for the script to bundle
    let target_release = repo_root.join("target/release/quire");
    if !target_release.exists() {
        if let Some(parent) = target_release.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&target_release, b"#!/bin/sh\necho 'quire dummy'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target_release, std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
    }

    let status = Command::new(&script_path)
        .arg("native")
        .arg(out_dir.path())
        .current_dir(repo_root)
        .status()
        .expect("run bundle.sh");

    assert!(status.success(), "bundle.sh must exit successfully");

    let app_dir = out_dir.path().join("Quire.app");
    assert!(app_dir.exists(), "Quire.app must exist");

    let binary = app_dir.join("Contents/MacOS/quire");
    assert!(binary.exists(), "Contents/MacOS/quire must exist");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&binary).unwrap().permissions().mode();
        assert!(mode & 0o111 != 0, "binary in bundle must be executable");
    }

    let plist = app_dir.join("Contents/Info.plist");
    assert!(plist.exists(), "Contents/Info.plist must exist");
}
