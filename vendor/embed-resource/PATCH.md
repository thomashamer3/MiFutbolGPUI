# Parche local de embed-resource 3.0.12

- **Origen:** `embed-resource` 3.0.12 de crates.io, licencia MIT (ver `LICENSE`).
- **Motivo:** en Windows con toolchain GNU (`x86_64-pc-windows-gnu`), `windres`
  reenvía los directorios `--include-dir` al preprocesador de GCC sin
  escaparlos. Si `OUT_DIR` contiene espacios (por ejemplo
  `D:\ANIME\Libros\Lenguaje C\Proyectos\...\target`), GCC parte la ruta y
  falla con `cc1.exe: fatal error: ... No such file or directory`.
- **Cambio:** en `CompilerType::WindRes` de `src/lib.rs`, `windres` se ejecuta
  con `current_dir(OUT_DIR)`, salida relativa (`lib<prefix>.a`),
  `--include-dir .` y las rutas de entrada/include resueltas a absolutas antes
  de cambiar de directorio. Así los argumentos que llegan a GCC no contienen
  espacios y el recurso se escribe igualmente en `OUT_DIR`.
- **Alcance:** solo afecta la rama GNU/windres; MSVC y LLVM-RC no cambian.
  `apply_parameters` queda limitada a MSVC, la única rama que todavía la usa.
- **Revertir:** eliminar la sección `[patch.crates-io]` de `Cargo.toml` y esta
  carpeta. El error de rutas con espacios volverá a aparecer en Windows GNU.
