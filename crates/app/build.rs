fn main() {
    println!("cargo:rerun-if-changed=../../assets/brand/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/brand/icon.ico").set("ProductName", "Zionly Live Studio").set("FileDescription", "Zionly Live Studio");
        if let Err(e) = res.compile() {
            println!("cargo:warning=ikon Windows tidak tertanam: {e}");
        }
    }
}
