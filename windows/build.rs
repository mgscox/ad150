//! Puts the icons, the version and the manifest in `ad150.exe`.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon");
    println!("cargo:rerun-if-changed=ad150.manifest");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../app/Cargo.toml");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let value = |file: &str, name: &str| {
        let text = std::fs::read_to_string(file).unwrap_or_else(|_| panic!("{file} is there"));
        let start = format!("{name} = \"");
        let found = text.lines().find_map(|line| line.strip_prefix(&start)?.strip_suffix('"'));
        found.unwrap_or_else(|| panic!("{file} has a {name}")).to_owned()
    };
    // The one place that has each. The installer takes them from the program.
    let (version, publisher) = (value("../app/Cargo.toml", "version"), value("Cargo.toml", "publisher"));
    let mut numbers = version.split(['.', '-', '+']).map_while(|part| part.parse::<u64>().ok());
    let packed = (0..4).fold(0, |packed, _| packed << 16 | numbers.next().unwrap_or(0));
    winresource::WindowsResource::new()
        .set_icon_with_id("icon/ad150.ico", "1")
        .set_icon_with_id("icon/ad150-off.ico", "2")
        .set_manifest_file("ad150.manifest")
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set("CompanyName", &publisher)
        .set("ProductName", "ad150")
        // What Windows calls the app in Task Manager and the like.
        .set("FileDescription", "ad150")
        .set("OriginalFilename", "ad150.exe")
        .set("LegalCopyright", "MIT licence, with parts under the GPLv3: see Licences.txt")
        .compile()
        .expect("Windows' resource compiler works");
}
