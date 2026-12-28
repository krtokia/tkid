#[test]
fn local_rp() {
    let status = std::process::Command::new("node")
        .args(["tests/rp.mjs", env!("CARGO_BIN_EXE_tkid")])
        .status()
        .expect("Node.js 24 is required for the independent RP");
    assert!(status.success());
}
