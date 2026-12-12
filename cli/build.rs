// Same icon as pivxel.exe.
fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../assets/pivxel.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/pivxel.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the exe icon: {}", e);
        }
    }
}
