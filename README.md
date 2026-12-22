# MiFutbolGPUI

Cliente de escritorio de MiFutbol en Rust + GPUI: login de perfiles, los 28
módulos del núcleo, búsqueda global, notificaciones, temas, tamaño de texto e
idioma español/inglés.

## Estructura

```text
crates/
  mifutbol-core/   dominio, SQLite (migraciones 001–022), auth y servicios
  mifutbol-gpui/   aplicación de escritorio (GPUI + gpui-kit)
instalador/        script de Inno Setup, entrada de escritorio e icono para Linux
vendor/
  embed-resource/  parche local para compilar recursos Windows con rutas con espacios
```

La dependencia siempre va de `mifutbol-gpui` hacia `mifutbol-core`; el núcleo
no depende de GPUI ni de ninguna TUI.

En `mifutbol-gpui/src`, cada módulo es un controlador sin GPUI que implementa
`Modulo` (`modulos/mod.rs`): pestañas, listado, ficha, formulario y acciones.
Una sola pantalla (`vista.rs`) los dibuja a todos y ejecuta cada consulta en
segundo plano con `sesion.rs`. Para agregar un módulo basta con escribir su
controlador, registrarlo en `modulos::de` y sumar sus textos en inglés a
`textos.rs`; `modulos/pruebas.rs` falla si falta alguno.

## Requisitos

- Rust 1.89 o superior (edition 2024). Probado con Rust 1.100.1.
- **Windows:** Windows 10/11 con Direct3D 11.
- **Linux:** servidor gráfico Wayland o X11 y Vulkan/OpenGL compatible.
  Para compilar en Ubuntu/Debian instalar las dependencias de desarrollo:

  ```bash
  sudo apt-get install -y pkg-config libfreetype-dev libfontconfig1-dev \
    libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev \
    libwayland-dev libxrandr-dev libxi-dev libxcursor-dev \
    libegl-dev libgl1-mesa-dev
  ```

## Compilar y ejecutar

```bash
cargo run -p mifutbol-gpui
```

La primera compilación es lenta (GPUI y SQLite incluidos).

> **Windows con espacios en la ruta:** no hace falta configurar nada. El
> workspace incluye un parche local de `embed-resource` 3.0.12 (ver
> `vendor/embed-resource/PATCH.md`) que corrige cómo `windres` recibe las rutas
> con espacios; `cargo run -p mifutbol-gpui` funciona desde `Lenguaje C` u otra
> ruta con espacios usando el `target/` normal del proyecto.

## Instalar

**Windows** (con [Inno Setup 6](https://jrsoftware.org/isinfo.php)):

```powershell
cargo build --release -p mifutbol-gpui
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" instalador\MiFutbolGPUI.iss
```

El instalador queda en `dist/`. No pide permisos de administrador y, al
desinstalar, conserva los datos de los perfiles.

El icono de Windows y Linux se dibuja con `crates/mifutbol-gpui/assets/icono.py`
(necesita Python con Pillow); solo hace falta ejecutarlo para cambiarlo.

**Linux:**

```bash
cargo build --release -p mifutbol-gpui
sh instalador/instalar-linux.sh   # en ~/.local; PREFIX=/usr/local para todos
```

## Venir de MiFutbolC

- **Perfiles completos:** el inicio de sesión muestra «Importar perfiles de
  MiFutbolC» cuando encuentra allí perfiles que aquí no existen. Conserva las
  contraseñas.
- **Una base suelta:** Ajustes › Datos importa un archivo `mifutbol_*.db` en el
  perfil abierto, con una copia previa.

En ambos casos el origen solo se lee, y al terminar se listan los datos sin
equivalente y las imágenes que no se encontraron.

## Datos y perfiles

- Los perfiles se guardan en `users.db`, compatible con MiFutbolC (PBKDF2
  `600000` iteraciones y hashes FNV-1a legados con rehash automático).
- Cada perfil usa su propia base `mifutbol_<usuario>.db` en el directorio de
  datos de la aplicación.
- `MIFUTBOL_USERS_DB` permite apuntar a un `users.db` existente.
- `MIFUTBOL_HOME` cambia el directorio de datos completo; sirve para probar sin
  tocar los datos reales.
- Las copias de seguridad están en `backups/<usuario>/`. Se guarda una por día
  al entrar al perfil (Ajustes › Datos define cuántos días se conservan) y otra
  antes de restaurar, importar, compactar o reparar.
- La contraseña protege la entrada al perfil; no cifra su base de datos.
- Eliminar un perfil lo quita del inicio de sesión y conserva su archivo de
  datos en el disco.
- Solo se permite una instancia a la vez mediante `mifutbol.lock`.
- El log se escribe en `mifutbol-gpui.log` dentro del directorio de datos.

## Calidad

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

El CI de GitHub Actions (`.github/workflows/ci.yml`) ejecuta estos pasos en
Windows y Ubuntu, además de compilar el binario de escritorio.

## Atajos

| Tecla | Acción |
|-------|--------|
| `Ctrl+K` | Búsqueda global |
| `Ctrl+N` | Nuevo registro |
| `Ctrl+F` | Buscar en el listado |
| `Ctrl+S` | Guardar el formulario |
| `Esc` | Cancelar |
| `F5` | Actualizar |

## Estado

- [x] Workspace y `mifutbol-core` sin TUI.
- [x] Login/creación de perfiles, sidebar por modo, Inicio y Ajustes.
- [x] Los 28 módulos, Notificaciones, Búsqueda global y tareas de inicio.
- [x] CI con `fmt`, `clippy` y `test` en Windows y Ubuntu.
- [x] Instalador de Windows y entrada de escritorio de Linux.
- [x] Aviso de versiones nuevas: consulta una vez por día las publicaciones de
  `thomashamer3/MiFutbolGPUI`; mientras no haya ninguna, no avisa. Se apaga en
  Ajustes › Datos.
- [ ] Probar la sincronización contra un PocketBase real, y la aplicación en
  Linux y en un equipo sin herramientas de desarrollo.

## Licencia

Copyright (C) 2026 Thomas Hamer.

Este proyecto se distribuye bajo la **GNU General Public License v3.0** (ver
[LICENSE](LICENSE)): se puede usar, estudiar, modificar y redistribuir, y las
versiones modificadas que se publiquen deben conservar la misma licencia.

`vendor/embed-resource/` es código de terceros y conserva su licencia MIT.
