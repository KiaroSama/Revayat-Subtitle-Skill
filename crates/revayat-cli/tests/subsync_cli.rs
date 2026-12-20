#![forbid(unsafe_code)]

use std::process::Command;

#[test]
fn help_and_version_work_after_options() {
    for (flag, expected) in [("--help", "Usage:"), ("-V", env!("CARGO_PKG_VERSION"))] {
        let result = Command::new(env!("CARGO_BIN_EXE_revayat-subtitle"))
            .arg("subsync")
            .args(["--audio-stream=1", flag])
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains(expected));
    }
}
