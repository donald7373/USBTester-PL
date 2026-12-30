#[test]
fn offline_catalog() {
    for (q, expected) in [("EF 40 18", "SPI NOR"), ("0b:11", "SPI NAND"),
        ("2C8801A7A9000000", "SLC"), ("mt29f1t08gblcen48r3wc1-m", "QLC"),
        ("MT29F512G08EBLKEB47T3WC1-M", "TLC"), ("AD D3 10 A6 34 00", "H27U8G8F2M"),
        ("not-a-part", "brak zgodności")] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_flashtester")).args(["catalog",q]).output().unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains(expected), "{q}: {out:?}");
    }
}
