fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icon.ico").set("ProductName", "EcoFlow Desk").set("FileDescription", "EcoFlow Desk").set("OriginalFilename", "EcoFlowDesk.exe");
    res.compile().expect("ресурсы exe");
}
