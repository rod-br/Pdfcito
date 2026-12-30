fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // El ícono y los datos que muestra el Explorador de Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set("ProductName", "Pdfcito").set("FileDescription", "Pdfcito");
        r.compile().expect("recursos de Windows");
    }
}
