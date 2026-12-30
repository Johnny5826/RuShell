use super::*;
use crate::credentials::encode;
use tempfile::tempdir;

#[test]
fn complete_desktop_file_with_unicode_and_no_secrets() {
    let mut s = SessionConfig::new_rdp("root", "Demo", "192.0.2.30", r"DEMO\测试用户");
    s.password = encode("demo");
    let text = rdp_file_text(&s);
    let expected = [
        "full address:s:192.0.2.30:3389",
        r"username:s:DEMO\测试用户",
        "screen mode id:i:1",
        "use multimon:i:0",
        "desktopwidth:i:1920",
        "desktopheight:i:1080",
        "session bpp:i:32",
        "compression:i:1",
        "keyboardhook:i:2",
        "displayconnectionbar:i:1",
        "disable wallpaper:i:1",
        "allow font smoothing:i:1",
        "allow desktop composition:i:1",
        "redirectclipboard:i:1",
        "redirectprinters:i:0",
        "redirectcomports:i:0",
        "redirectsmartcards:i:0",
        "redirectposdevices:i:0",
        "audiocapturemode:i:0",
        "videoplaybackmode:i:1",
        "authentication level:i:2",
        "promptcredentialonce:i:1",
        "prompt for credentials:i:0",
        "enablecredsspsupport:i:1",
        "remoteapplicationmode:i:0",
        "negotiate security layer:i:1",
        "drivestoredirect:s:*",
        "networkautodetect:i:0",
        "bandwidthautodetect:i:0",
    ];
    assert_eq!(text, expected.join("\r\n") + "\r\n");
    assert!(!text.contains("demo") && !text.contains(&s.password));
    let bytes = rdp_file_bytes(&s);
    assert_eq!(&bytes[..2], &[0xff, 0xfe]);
    assert_eq!(bytes.len() % 2, 0);
    let decoded: Vec<_> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    assert_eq!(String::from_utf16(&decoded).unwrap(), text);
    assert_eq!(resolution(&s), "1920 × 1080");
}

#[test]
fn custom_fullscreen_network_drives_and_sanitized_fields() {
    let mut s = SessionConfig::new_rdp("", "", "2001:db8::1\r\n\0", "d\te\r\nm\u{2028}o");
    s.port = 3390;
    s.custom_size = true;
    (s.width, s.height) = (2560, 1440);
    assert_eq!(resolution(&s), "自定义 2560 × 1440");
    s.fullscreen = true;
    s.accelerate = true;
    s.drivestoredirect = false;
    assert_eq!(resolution(&s), "全屏");
    for host in ["2001:db8::1\r\n\0", "[2001:db8::1]"] {
        s.host = host.into();
        let text = rdp_file_text(&s);
        assert_eq!(text.lines().count(), 29);
        for expected in [
            "full address:s:[2001:db8::1]:3390",
            "username:s:demo",
            "desktopwidth:i:2560",
            "desktopheight:i:1440",
            "screen mode id:i:2",
            "networkautodetect:i:1",
            "bandwidthautodetect:i:1",
            "drivestoredirect:s:",
        ] {
            assert!(text.lines().any(|line| line == expected), "{expected}");
        }
    }
    s.host = "demo\r\nother:s:host".into();
    s.user_name = "user\r\nredirectprinters:i:1".into();
    assert_eq!(rdp_file_text(&s).lines().count(), 29);
    for (input, expected) in [
        ((-1, 0), (1920, 1080)),
        ((1, 2), (640, 480)),
        ((9999, 9999), (7680, 4320)),
        ((0, 720), (1920, 720)),
    ] {
        (s.width, s.height) = input;
        assert_eq!(dimensions(&s), expected);
        assert!(rdp_file_text(&s).contains(&format!(
            "desktopwidth:i:{}\r\ndesktopheight:i:{}\r\n",
            expected.0, expected.1
        )));
    }
}

#[test]
fn safe_paths_atomic_replacement_and_non_overwriting_export() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("演示 会话");
    let mut s = SessionConfig::new_rdp("", "", "demo.example", "demo");
    for (id, name) in [
        ("../../abc_123-中文", "abc_123-.rdp"),
        (r"..\///.::", "session.rdp"),
        ("", "session.rdp"),
        ("NuL", "_NuL.rdp"),
        ("COM1", "_COM1.rdp"),
        (r"C:\Example\bad.name", "CExamplebadname.rdp"),
    ] {
        s.id = id.into();
        let expected = root.join("rdp").join(name);
        assert_eq!(rdp_file_path(&root, &s), expected);
        let path = write_rdp_file(&root, &s).unwrap();
        assert_eq!(path, expected);
        assert_eq!(fs::read(&path).unwrap(), rdp_file_bytes(&s));
        assert_eq!(
            mstsc_command(&path),
            (
                std::ffi::OsString::from("mstsc.exe"),
                vec![path.as_os_str().to_owned()],
            )
        );
    }
    let first = export_rdp_file(&root, &s).unwrap();
    let old = rdp_file_bytes(&s);
    s.fullscreen = true;
    let path = write_rdp_file(&root, &s).unwrap();
    let next = export_rdp_file(&root, &s).unwrap();
    assert_eq!(first.parent(), Some(root.join("downloads").as_path()));
    assert_ne!(first, next);
    assert_eq!(fs::read(first).unwrap(), old);
    assert_eq!(fs::read(next).unwrap(), rdp_file_bytes(&s));
    assert_eq!(fs::read(path).unwrap(), rdp_file_bytes(&s));
}

#[test]
#[cfg(windows)]
fn mstsc_preserves_non_unicode_windows_paths() {
    use std::os::windows::ffi::OsStringExt;
    let mut path = PathBuf::from(r"C:\RDP Files");
    path.push(OsString::from_wide(&[0xd800, 46, 114, 100, 112]));
    assert!(path.to_str().is_none());
    let (_, args) = mstsc_command(&path);
    assert_eq!(args, [path.as_os_str()]);
}

#[test]
fn writing_a_desktop_file_cannot_modify_a_link_target() {
    let dir = tempdir().unwrap();
    let s = SessionConfig::new_rdp("", "", "demo.example", "");
    let root = dir.path().join("data");
    fs::create_dir_all(root.join("rdp")).unwrap();
    let other = dir.path().join("example");
    fs::write(&other, "keep").unwrap();
    fs::hard_link(&other, rdp_file_path(&root, &s)).unwrap();
    write_rdp_file(&root, &s).unwrap();
    assert_eq!(fs::read(other).unwrap(), b"keep");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path(), root.join("downloads")).unwrap();
        assert!(export_rdp_file(&root, &s).is_err());
    }
}

#[test]
fn credential_hosts_and_ports() {
    assert_eq!(
        credential_targets("demo.example", 3389),
        ["TERMSRV/demo.example"]
    );
    assert_eq!(
        credential_targets("demo.exam\r\nple", 3390),
        ["TERMSRV/demo.example", "TERMSRV/demo.example:3390"]
    );
}
