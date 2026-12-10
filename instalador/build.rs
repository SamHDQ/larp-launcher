// El icono del instalador: el mismo del launcher.
fn main() {
    println!("cargo:rerun-if-changed=../assets/icono.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../assets/icono.ico");
    res.set("FileDescription", "Instalador de Larp Launcher");
    res.set("ProductName", "Larp Launcher");
    res.compile().expect("no pude poner el icono");
}
