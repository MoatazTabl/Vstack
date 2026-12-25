fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/vstack.ico");
    // Only when it is built on Windows.
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icons/vstack.ico")
        .set("ProductName", "Vstack")
        .set("FileDescription", "Vstack")
        .compile()
        .expect("the resource compiler of Windows is needed");
}
