//! Incrusta el icono en el ejecutable de Windows. GPUI toma el recurso 1 para
//! la ventana y la barra de tareas.

fn main() {
    println!("cargo::rerun-if-changed=assets/mifutbol.rc");
    println!("cargo::rerun-if-changed=assets/mifutbol.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/mifutbol.rc", embed_resource::NONE)
            .manifest_required()
            .expect("no se pudo incrustar el icono");
    }
}
