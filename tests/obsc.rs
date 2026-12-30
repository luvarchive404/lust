//! `obsc new` then `obsc run`. Needs ml64 and link, like the codegen tests.
#![cfg(windows)]

use std::process::Command;
use std::{env, fs, process};

#[test]
fn new_project_runs() {
    let folder = env::temp_dir().join(format!("obsc-test-{}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    let obsc = env!("CARGO_BIN_EXE_obsc");

    let new = || Command::new(obsc).args(["new", "myapp"]).current_dir(&folder).output().unwrap();
    assert!(new().status.success());
    assert!(!new().status.success(), "must not overwrite a project");

    let ran = Command::new(obsc).arg("run").current_dir(folder.join("myapp")).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("Hello, World!"));
    let _ = fs::remove_dir_all(&folder);
}
