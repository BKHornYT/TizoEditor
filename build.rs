fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/app.ico").set("ProductName", "TizoEditor").set("FileDescription", "TizoEditor");
    let _ = res.compile();
}
