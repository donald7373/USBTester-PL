use flashtester::{ctx::Ctx, fulltest, perf};
use std::path::Path;

fn directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let result = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:FT_TEST_LINK -Value $env:FT_TEST_TARGET -ErrorAction Stop | Out-Null"])
            .env("FT_TEST_LINK", link).env("FT_TEST_TARGET", target).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
}

#[test]
fn cleanup_and_small_files_refuse_a_linked_parent() {
    let base = std::env::temp_dir().join(format!("flashtester-links-{}-{}", std::process::id(), flashtester::pattern::new_tag()));
    let root = base.join("drive");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    for name in ["bench", "small", "probe"] {
        std::fs::create_dir(outside.join(name)).unwrap();
        std::fs::write(outside.join(name).join("sentinel"), b"keep me").unwrap();
    }
    let link = root.join("FlashTester");
    directory_link(&outside, &link);
    for name in ["bench", "small", "probe"] {
        assert!(fulltest::remove_data_dir(&link.join(name)).is_err());
        assert!(fulltest::make_dir(&link.join(name)).is_err());
    }
    let result = perf::run_small_files(&link.join("small"), 1, &Ctx::new());
    assert!(!result.ok());
    for name in ["bench", "small", "probe"] {
        assert_eq!(std::fs::read(outside.join(name).join("sentinel")).unwrap(), b"keep me");
    }
    // Remove the link itself before recursively removing our temporary fixtures.
    #[cfg(windows)]
    std::fs::remove_dir(&link).unwrap();
    #[cfg(unix)]
    std::fs::remove_file(&link).unwrap();
    std::fs::remove_dir_all(base).unwrap();
}
fn fixture() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("usbtester-isolation-{}", flashtester::pattern::new_tag()));
    std::fs::create_dir(&root).unwrap();
    root
}

#[test]
fn cleanup_preserves_unrelated_data() {
    let root=fixture();
    let dir=fulltest::data_dir(&root);
    for sub in ["small","probe"] { std::fs::create_dir_all(dir.join(sub)).unwrap(); }
    let names=["small/photo.jpg","probe/notes.txt","notes.ftp","custom.ftd","iops.fti"];
    for name in names { std::fs::write(dir.join(name),b"keep").unwrap(); }
    let result=fulltest::clean(&root);
    let kept=names.map(|name| std::fs::read(dir.join(name)).unwrap_or_default());
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(result.unwrap(),(0,0));
    assert!(kept.iter().all(|v| v==b"keep"));
}

#[test]
fn cleanup_refuses_unowned_test_names() {
    for name in ["00001.ftd", "manifest.json", "00001.FTD"] {
        let root=fixture();
        let dir=fulltest::data_dir(&root);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(name),b"not a test").unwrap();
        let result=fulltest::clean(&root);
        let kept=std::fs::read(dir.join(name));
        std::fs::remove_dir_all(root).unwrap();
        assert!(result.is_err() && kept.unwrap()==b"not a test", "{name}");
    }
}

#[test]
fn existing_iops_file_is_never_replaced() {
    let root=fixture(); let path=root.join("iops.fti");
    std::fs::write(&path,b"keep").unwrap();
    let result=perf::make_iops_file(&path,4096,&Ctx::new());
    let kept=std::fs::read(&path);
    std::fs::remove_dir_all(root).unwrap();
    assert!(result.is_err() && kept.unwrap()==b"keep");
}

#[test]
fn small_file_test_never_reuses_existing_directory() {
    let root=fixture(); let path=root.join("small");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("f000000.dat"),b"keep").unwrap();
    let result=perf::run_small_files(&path,10,&Ctx::new());
    let kept=std::fs::read(path.join("f000000.dat"));
    std::fs::remove_dir_all(root).unwrap();
    assert!(!result.ok() && kept.unwrap()==b"keep");
}
#[test]
fn cleanup_validates_all_candidates_before_deleting_any() {
    use flashtester::{dev::FILE_SIZE,pattern::Pattern};
    let root=fixture(); let dir=fulltest::data_dir(&root);
    std::fs::create_dir(&dir).unwrap();
    let m=fulltest::Manifest { tool:"FlashTester 0.4.5".into(), created:"test".into(),mode:"file".into(),
        pattern:Pattern::Seeded { tag:42 },bytes:FILE_SIZE+4096,complete:false,file_size:FILE_SIZE,
        disk_id:None,disk_instance:None,volume_guid:None,claimed:FILE_SIZE*2 };
    std::fs::write(dir.join(fulltest::MANIFEST),serde_json::to_vec(&m).unwrap()).unwrap();
    let mut sector=[0;4096]; m.pattern.fill(0,&mut sector);
    std::fs::write(dir.join("00001.ftd"),sector).unwrap();
    std::fs::write(dir.join("00002.ftd"),b"unrelated").unwrap();
    let refused=fulltest::clean(&root).is_err();
    let kept=dir.join("00001.ftd").exists() && dir.join(fulltest::MANIFEST).exists();
    if refused { std::fs::remove_file(dir.join("00002.ftd")).unwrap(); }
    let cleaned=fulltest::clean(&root).is_ok() && !dir.exists();
    std::fs::remove_dir_all(root).unwrap();
    assert!(refused && kept && cleaned);
}
#[test]
fn small_file_progress_reaches_total_when_last_file_was_deleted() {
    let root=fixture(); let ctx=Ctx::new();
    let result=perf::run_small_files(&root.join("small"),10,&ctx);
    std::fs::remove_dir_all(root).unwrap();
    assert!(result.ok());
    assert_eq!(ctx.status().done,ctx.status().total);
}

#[test]
fn cancelled_small_files_do_not_claim_success() {
    let root=fixture(); let ctx=Ctx::new(); ctx.cancel();
    let result=perf::run_small_files(&root.join("small"),11,&ctx);
    std::fs::remove_dir_all(root).unwrap();
    assert!(!result.summary_lines().join(" ").contains("File names and contents match"));
}
