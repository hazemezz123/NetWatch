fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");

    // tauri-winres canonicalizes the app icon path and escapes apostrophes in it
    // with a backslash, which rc.exe treats as a literal path character and cannot
    // find. This workspace's absolute path contains an apostrophe, so stage a copy
    // of the icon in the temp directory (whose path has no apostrophe) and point
    // tauri-build at that copy just for the duration of resource compilation.
    let staged = std::env::temp_dir().join(format!("netwatch-ui-icon-{}.ico", std::process::id()));
    std::fs::copy("icons/icon.ico", &staged)
        .expect("stage icon.ico for Windows resource compilation");

    let result = tauri_build::try_build(
        tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new().window_icon_path(&staged)),
    );
    let _ = std::fs::remove_file(&staged);
    result.expect("failed to run tauri-build");
}
