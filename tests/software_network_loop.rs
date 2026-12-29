// Copyright (C) Jörg Schröder
//! Integration test for the software and network-carryover verbs —
//! against a real installed system, with real apt over real network.
//!
//! Honest prerequisites, stated plainly:
//! - NETWORK REQUIRED: the software verb runs apt-get update and a
//!   real installation inside the target chroot. This test proves
//!   the production path or it proves nothing — no mocks.
//! - The network-carryover test places one DUMMY connection file
//!   into the host's /etc/NetworkManager/system-connections for the
//!   duration of the test and removes it afterwards — a minimal,
//!   documented, reversible host interaction, because the verb reads
//!   a fixed system location and the test must honor production
//!   reality. The file carries no real credentials.

mod common;

use buri::protocol::verb::{SoftwareArgs, Verb};

use common::fixture::ensure_squashfs;
use common::install::install_system;
use common::{expect_error, expect_result, setup_loop, Session};

/// The dummy iwd profile planted beside the NM one — valid .psk
/// shape, no real credential material. iwd's own format: bracketed
/// sections, keys underneath.
const DUMMY_IWD_PROFILE: &str = "[Security]\n\
Passphrase=not-a-real-password\n\
\n\
[Settings]\n\
AutoConnect=true\n";

/// The dummy connection planted for the carryover test — valid
/// keyfile shape, no real credential material.
const DUMMY_CONNECTION: &str = "[connection]\n\
id=buri-test-dummy\n\
type=wifi\n\
\n\
[wifi]\n\
ssid=BuriTestNet\n\
\n\
[wifi-security]\n\
key-mgmt=wpa-psk\n\
psk=dummy-not-a-real-password\n";

/// The full roundtrip — install once, then exercise both verbs
/// against the result, exactly as production orchestration would.
#[test]
#[ignore = "requires root and network — tests/run-root-tests.sh"]
fn software_and_network_roundtrip() {
    assert!(unsafe { libc::geteuid() } == 0, "must run as root");
    let _lock = common::TargetLock::acquire();
    let _cleanup = common::TargetCleanup::for_mapping("buri-root");
    let _watch = common::HostMountGuard::watch(concat!(module_path!(), "::", line!()));
    let fixture = ensure_squashfs();
    // 16 GiB — the floor of a plausible desktop install target.
    // The base tree alone is over 700 MiB, the update pass can add a
    // kernel generation, and a flatpak runtime weighs around a
    // gigabyte installed plus staging margins. Four gigabytes — the
    // boot tests' size — is simply not an honest model of what this
    // channel's real usage costs; the backing file is sparse, so the
    // honest size costs the host nothing.
    let disk = setup_loop(16 * 1024 * 1024 * 1024);
    let mut session = Session::spawn();
    install_system(&mut session, &disk, &fixture, false, true);

    // --- software: the apt path with a tiny, service-free package.
    // hello is the canonical choice: minimal, no maintainer scripts
    // beyond the trivial, no daemons, no debconf.
    let sw = expect_result(session.call(Verb::Software(SoftwareArgs {
        apt_packages: vec!["hello".to_string()],
        deb_files: vec![],
    })));
    assert!(
        sw["apt_installed"]
            .as_array()
            .expect("list")
            .iter()
            .any(|p| p == "hello"),
        "hello reported installed"
    );
    // Independent truth: the binary exists inside the target.
    assert!(
        std::path::Path::new("/run/buri/target/usr/bin/hello").exists(),
        "hello binary present in target"
    );

    // Negative matrix — the refusals that protect every real run.
    let (code, _) = expect_error(session.call(Verb::Software(SoftwareArgs {
        apt_packages: vec![],
        deb_files: vec![],
    })));
    assert_eq!(code, "software.empty");
    let (code, _) = expect_error(session.call(Verb::Software(SoftwareArgs {
        apt_packages: vec!["-evil".to_string()],
        deb_files: vec![],
    })));
    assert_eq!(code, "software.name");
    let (code, _) = expect_error(session.call(Verb::Software(SoftwareArgs {
        apt_packages: vec![],
        deb_files: vec!["/nonexistent/artifact.deb".to_string()],
    })));
    assert_eq!(code, "software.deb");

    // --- remove_packages: hello entered the target above, now the
    // subtraction pass must take it back out — the exact verb the
    // deselection semantics of the real installer runs on.
    let rm = expect_result(session.call(Verb::RemovePackages(
        buri::protocol::verb::RemovePackagesArgs {
            packages: vec!["hello".to_string()],
        },
    )));
    assert!(
        rm["removed"]
            .as_array()
            .expect("list")
            .iter()
            .any(|p| p == "hello"),
        "hello reported removed"
    );
    assert!(
        !std::path::Path::new("/run/buri/target/usr/bin/hello").exists(),
        "hello binary gone from target after removal"
    );
    // The negative shapes — a removal of nothing must refuse.
    let (code, _) = expect_error(session.call(Verb::RemovePackages(
        buri::protocol::verb::RemovePackagesArgs { packages: vec![] },
    )));
    assert_eq!(code, "remove.empty");
    let (code, _) = expect_error(session.call(Verb::RemovePackages(
        buri::protocol::verb::RemovePackagesArgs {
            packages: vec!["-evil".to_string()],
        },
    )));
    assert_eq!(code, "remove.name");

    // --- system_update: the freshness pass the user can opt into —
    // the exact production position between removal and additions.
    // The fixture is built from current repositories, so the honest
    // expectation is zero or few moved packages; what this proves is
    // the full e2e path: chroot entered, apt metadata refreshed
    // against the real mirrors, dist-upgrade executed, measured
    // report returned. A verb that only claims to have run is worth
    // nothing — the report shape is the contract.
    let upd = expect_result(session.call(Verb::SystemUpdate));
    assert!(
        upd["upgradable_before"].is_u64() && upd["upgradable_after"].is_u64(),
        "update pass reports measured before/after truth"
    );
    assert_eq!(
        upd["upgraded"].as_u64().expect("number"),
        upd["upgradable_before"]
            .as_u64()
            .expect("number")
            .saturating_sub(upd["upgradable_after"].as_u64().expect("number")),
        "upgraded count is the honest before-minus-after difference"
    );

    // --- install_medium_debs: build real test artifacts with dpkg-deb
    // — one amd64, one i386 so the multiarch path is exercised — then
    // prove both land installed inside the target.
    let build = std::path::Path::new("/tmp/buri-medtest-build");
    let debs_dir = std::path::Path::new("/tmp/buri-medtest-debs");
    let _ = std::fs::remove_dir_all(build);
    let _ = std::fs::remove_dir_all(debs_dir);
    std::fs::create_dir_all(debs_dir).expect("debs dir");
    for (package, arch) in [("buri-medtest-a", "amd64"), ("buri-medtest-b", "i386")] {
        let root = build.join(package);
        std::fs::create_dir_all(root.join("DEBIAN")).expect("control dir");
        std::fs::create_dir_all(root.join("usr/share/buri-medtest")).expect("data dir");
        std::fs::write(
            root.join("DEBIAN/control"),
            format!(
                "Package: {package}\nVersion: 1.0-1\nArchitecture: {arch}\n\
                 Maintainer: buri integration test\n\
                 Description: integration test artifact — proves the medium-deb path\n"
            ),
        )
        .expect("control writable");
        std::fs::write(
            root.join(format!("usr/share/buri-medtest/marker-{package}")),
            format!("{package} present\n"),
        )
        .expect("marker writable");
        let status = std::process::Command::new("dpkg-deb")
            .args(["--build", &root.to_string_lossy()])
            .status()
            .expect("dpkg-deb runs");
        assert!(status.success(), "dpkg-deb build of {package}");
        std::fs::rename(
            build.join(format!("{package}.deb")),
            debs_dir.join(format!("{package}_1.0-1_{arch}.deb")),
        )
        .expect("deb moved with production-shaped name");
    }
    let md = expect_result(session.call(Verb::InstallMediumDebs(
        buri::protocol::verb::InstallMediumDebsArgs {
            directory: debs_dir.to_string_lossy().into_owned(),
        },
    )));
    assert_eq!(
        md["installed"].as_array().expect("list").len(),
        2,
        "both artifacts reported installed"
    );
    // Independent truth inside the target: both packages query as
    // installed through the helper-free file evidence.
    assert!(
        std::path::Path::new("/run/buri/target/usr/share/buri-medtest/marker-buri-medtest-a")
            .exists(),
        "amd64 artifact payload present in target"
    );
    assert!(
        std::path::Path::new("/run/buri/target/usr/share/buri-medtest/marker-buri-medtest-b")
            .exists(),
        "i386 artifact payload present in target — multiarch path exercised"
    );
    // The negative shapes — nothing to install must refuse.
    let (code, _) = expect_error(session.call(Verb::InstallMediumDebs(
        buri::protocol::verb::InstallMediumDebsArgs {
            directory: "/nonexistent".to_string(),
        },
    )));
    assert_eq!(code, "mediumdebs.path");

    // --- install_github_release: the upstream-download channel,
    // proven against the real GitHub infrastructure with a small
    // honest artifact — bat ships a proper amd64 .deb of a few
    // megabytes. The test proves the whole path: API resolution,
    // exactly-one asset matching, download, staged installation,
    // dpkg verification inside the target.
    let gh = expect_result(session.call(Verb::InstallGithubRelease(
        buri::protocol::verb::InstallGithubReleaseArgs {
            repo: "sharkdp/bat".into(),
            asset_match: "_amd64.deb".into(),
        },
    )));
    assert_eq!(
        gh["github_repo"].as_str().expect("repo echoed"),
        "sharkdp/bat"
    );
    assert!(
        std::path::Path::new("/run/buri/target/usr/bin/bat").exists(),
        "bat binary landed in the target through the download channel"
    );
    // The refusal shapes — half-truths must never reach the network.
    let (code, _) = expect_error(session.call(Verb::InstallGithubRelease(
        buri::protocol::verb::InstallGithubReleaseArgs {
            repo: "no-slash-shape".into(),
            asset_match: ".deb".into(),
        },
    )));
    assert_eq!(code, "github.repo");
    let (code, _) = expect_error(session.call(Verb::InstallGithubRelease(
        buri::protocol::verb::InstallGithubReleaseArgs {
            repo: "sharkdp/bat".into(),
            asset_match: "this-matches-no-asset".into(),
        },
    )));
    assert_eq!(code, "github.assetmatch");

    // --- install_flatpak: the channel for software kept out of the
    // base distribution's package flow. Flatseal is the smallest
    // honest proof — a megabyte of app, plus whatever runtime the
    // installation pulls, exactly as production will. This is the
    // part of the test that costs real minutes on a cold cache;
    // the price of measuring the production truth instead of
    // assuming it.
    let fp = expect_result(session.call(Verb::InstallFlatpak(
        buri::protocol::verb::InstallFlatpakArgs {
            app_id: "com.github.tchx84.Flatseal".into(),
        },
    )));
    assert_eq!(
        fp["installed"].as_str().expect("app echoed"),
        "com.github.tchx84.Flatseal"
    );
    assert!(
        std::path::Path::new("/run/buri/target/var/lib/flatpak/app/com.github.tchx84.Flatseal")
            .exists(),
        "flatseal installed system-wide inside the target"
    );
    let (code, _) = expect_error(session.call(Verb::InstallFlatpak(
        buri::protocol::verb::InstallFlatpakArgs {
            app_id: "not-an-app-id".into(),
        },
    )));
    assert_eq!(code, "flatpak.appid");

    // --- network carryover: plant the dummies, run the verb, verify.
    // Both backend worlds get one plant each — the verb copies what
    // is actually there, and both truths must survive byte-exact.
    let nm_dir = std::path::Path::new("/etc/NetworkManager/system-connections");
    let planted = nm_dir.join("buri-test-dummy.nmconnection");
    let nm_existed = nm_dir.is_dir();
    if !nm_existed {
        std::fs::create_dir_all(nm_dir).expect("nm dir creatable");
    }
    std::fs::write(&planted, DUMMY_CONNECTION).expect("dummy plantable");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&planted, std::fs::Permissions::from_mode(0o600))
        .expect("dummy securable");

    let iwd_dir = std::path::Path::new("/var/lib/iwd");
    let iwd_planted = iwd_dir.join("buri-test-dummy.psk");
    let iwd_existed = iwd_dir.is_dir();
    if !iwd_existed {
        std::fs::create_dir_all(iwd_dir).expect("iwd dir creatable");
    }
    std::fs::write(&iwd_planted, DUMMY_IWD_PROFILE).expect("iwd dummy plantable");
    std::fs::set_permissions(&iwd_planted, std::fs::Permissions::from_mode(0o600))
        .expect("iwd dummy securable");

    // The host may carry real connections of its own — they would be
    // carried too, exactly as production dictates, so the count is a
    // lower bound. The point of this test is the DUMMY's treatment,
    // not the total.
    let nw = expect_result(session.call(Verb::NetworkCarryover));
    assert!(
        nw["carried"].as_u64().expect("count") >= 1,
        "at least the dummy carried"
    );

    // Independent truth in the target: file exists, content exact,
    // mode exactly 0600 — the credential-leak refusal.
    let carried_path =
        "/run/buri/target/etc/NetworkManager/system-connections/buri-test-dummy.nmconnection";
    let content = std::fs::read_to_string(carried_path).expect("carried file");
    assert_eq!(content, DUMMY_CONNECTION, "byte-exact carryover");
    let mode = std::fs::metadata(carried_path)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "0600 enforced, never inherited");

    // The same truth for the iwd world — the Heimdall stack's profiles
    // must survive the carry exactly like NM keyfiles do.
    let iwd_carried_path = "/run/buri/target/var/lib/iwd/buri-test-dummy.psk";
    let iwd_content = std::fs::read_to_string(iwd_carried_path).expect("iwd carried file");
    assert_eq!(iwd_content, DUMMY_IWD_PROFILE, "byte-exact iwd carryover");
    let iwd_mode = std::fs::metadata(iwd_carried_path)
        .expect("iwd meta")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(iwd_mode, 0o600, "iwd 0600 enforced, never inherited");

    // Host restoration — the dummies leave exactly the state they found.
    std::fs::remove_file(&planted).expect("dummy removable");
    if !nm_existed {
        std::fs::remove_dir(nm_dir).expect("nm dir removable when test created it");
    }
    std::fs::remove_file(&iwd_planted).expect("iwd dummy removable");
    if !iwd_existed {
        std::fs::remove_dir(iwd_dir).expect("iwd dir removable when test created it");
    }

    // Unmount duty — the pipeline was left mounted for the verbs.
    expect_result(
        session.call(Verb::Unmount(buri::protocol::verb::UnmountArgs {
            mountpoint: "/boot/efi".into(),
        })),
    );
    expect_result(
        session.call(Verb::Unmount(buri::protocol::verb::UnmountArgs {
            mountpoint: "/".into(),
        })),
    );
}
