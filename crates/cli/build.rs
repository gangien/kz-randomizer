fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set("ProductName", "KZ Randomizer")
        .set("FileDescription", "KZ Randomizer (command line)")
        .compile()
        .expect("the file properties need rc.exe from the Windows SDK");
}
