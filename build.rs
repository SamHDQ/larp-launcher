// El icono del exe (assets\icono.ico), que se ve en el Explorador, el menú Inicio y la barra de tareas.
fn main() {
    println!("cargo:rerun-if-changed=assets/icono.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icono.ico");
    res.set("FileDescription", "Larp Launcher");
    res.set("ProductName", "Larp Launcher");
    res.compile().expect("no pude poner el icono");
}
