//! Finds Microsoft's assembler and linker, so a normal terminal works too.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

pub struct Tools {
    pub ml64: PathBuf,
    pub link: PathBuf,
    pub kernel32: PathBuf,
}

/// Looks for an installed Visual Studio and Windows SDK. If either can't be
/// found, falls back to the plain names, which work in a developer prompt.
pub fn find() -> Tools {
    installed().unwrap_or_else(|| Tools {
        ml64: "ml64".into(),
        link: "link".into(),
        kernel32: "kernel32.lib".into(),
    })
}

fn installed() -> Option<Tools> {
    let programs = PathBuf::from(env::var_os("ProgramFiles(x86)")?);
    // vswhere comes with Visual Studio and always lives here.
    let output = Command::new(programs.join("Microsoft Visual Studio/Installer/vswhere.exe"))
        .args(["-latest", "-products", "*", "-utf8", "-property", "installationPath"])
        .args(["-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"])
        .output()
        .ok()?;
    let studio = String::from_utf8(output.stdout).ok()?;
    let studio = studio.trim();
    if studio.is_empty() {
        return None;
    }
    let bin = compiler_folder(Path::new(studio))?;
    Some(Tools {
        ml64: bin.join("ml64.exe"),
        link: bin.join("link.exe"),
        kernel32: newest_kernel32(&programs.join("Windows Kits/10/Lib"))?,
    })
}

/// The folder holding the 64-bit tools of Visual Studio's default C++ version.
fn compiler_folder(studio: &Path) -> Option<PathBuf> {
    let file = studio.join("VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt");
    let version = fs::read_to_string(file).ok()?;
    let bin = studio.join("VC/Tools/MSVC").join(version.trim()).join("bin/Hostx64/x64");
    (bin.join("ml64.exe").is_file() && bin.join("link.exe").is_file()).then_some(bin)
}

/// `kernel32.lib` from the newest Windows SDK that has one.
fn newest_kernel32(libraries: &Path) -> Option<PathBuf> {
    fs::read_dir(libraries)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let library = entry.path().join("um/x64/kernel32.lib");
            // Compare as numbers: 10.0.9 is older than 10.0.10.
            let version: Vec<u32> = entry
                .file_name()
                .to_str()?
                .split('.')
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?;
            library.is_file().then_some((version, library))
        })
        .max()
        .map(|(_, library)| library)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        env::temp_dir().join(format!("lust-tools-{}-{name}", std::process::id()))
    }

    #[test]
    fn picks_the_newest_complete_sdk() {
        let root = scratch("sdk");
        touch(root.join("10.0.9.0/um/x64/kernel32.lib"), "");
        touch(root.join("10.0.10.0/um/x64/kernel32.lib"), "");
        touch(root.join("10.0.11.0/um/x86/kernel32.lib"), "");
        assert_eq!(newest_kernel32(&root), Some(root.join("10.0.10.0/um/x64/kernel32.lib")));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn follows_the_default_compiler_version() {
        let studio = scratch("studio");
        touch(studio.join("VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"), "14.4\r\n");
        assert_eq!(compiler_folder(&studio), None);
        let bin = studio.join("VC/Tools/MSVC/14.4/bin/Hostx64/x64");
        touch(bin.join("ml64.exe"), "");
        touch(bin.join("link.exe"), "");
        assert_eq!(compiler_folder(&studio), Some(bin));
        let _ = fs::remove_dir_all(studio);
    }
}
