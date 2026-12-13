use std::env;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // Verifica se o sistema-alvo da compilação é o Windows
    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");

        // Em compilação cruzada de Linux para Windows (GNU), o winres pode
        // precisar do caminho explícito para o windres:
        if env::var("HOST").unwrap_or_default().contains("linux") {
            res.set_windres_path("x86_64-w64-mingw32-windres");
        }

        res.compile()
            .expect("Falha ao compilar o ícone no executável Windows");
    }
}
