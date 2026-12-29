//! Gives the Windows program its icon, name and version.
fn main() {
    println!("cargo::rerun-if-changed=assets/logo/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut about = winresource::WindowsResource::new();
    about.set_icon("assets/logo/icon.ico").set("ProductName", "onlauncher").set("FileDescription", "onlauncher");
    if let Err(error) = about.compile() {
        println!("cargo::warning=the program gets no icon: {error}");
    }
}
