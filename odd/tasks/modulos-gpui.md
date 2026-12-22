# Módulos GPUI pendientes

Objetivo: reemplazar el placeholder de los 27 módulos por pantallas GPUI reales sobre `mifutbol-core`.
Rama: ninguna (la carpeta no es un repositorio git, no hay commits). Entrega: una sola tanda local.
Pruebas: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`.

## Specs

- S1. "Completa todos los Modoulos Pendientes Utilizando GPUI": ningún `Module` (ni Ajustes) termina en la pantalla provisional `module_soon`; alcance funcional según `MiFutbolGPUI.md` §3.2 hasta donde llegan los servicios de `mifutbol-core`.
- S2. "debe ser Ligero": sin dependencias nuevas; un solo motor de pantalla para todos los módulos; el estado de un módulo se libera al salir.
- S3. "Rapido", "Optimo y Performante": ninguna consulta de módulos, exportación, red ni backup en el hilo de UI; tablas virtualizadas; respuestas obsoletas descartadas.
- S4. "Seguro": toda entrada pasa por los validadores del núcleo; confirmación antes de borrar o restaurar; backup previo a restaurar o importar; contraseñas en campos ocultos y borradas con `zeroize`; `unsafe_code = "forbid"`.
- S5. (Supuesto) Español e inglés en todos los textos fijos de las pantallas, como exige §10; los textos que arma el núcleo siguen en español.

## Tasks

- [x] T1 (S2, S3, S4) Motor: `modulos/mod.rs` (trait + tipos), `vista.rs` (entidad GPUI), sesión con DB en segundo plano. Ruta: inline. Evidencia: `vista::pruebas` (2 pruebas de ventana).
- [x] T2 (S1) Núcleo: Partidos, Camisetas, Canchas, Botines, Equipos. Ruta: inline. Evidencia: `modulos::pruebas`.
- [x] T3 (S1) Gestión: Lesiones, Financiamiento, Torneos, Temporadas, Recordatorios, Calendario. Ruta: inline. Evidencia: `modulos::pruebas`, incluido el flujo fixture → historial.
- [x] T4 (S1) Analítica: Estadísticas, Logros, Records, Análisis, Entrenador IA, Progresión. Ruta: inline. Evidencia: `modulos::pruebas`.
- [x] T5 (S1) Personal: Bienestar, Carrera, Colecciones, Tiendas, Multimedia, Amigos, Resumen, Tutorial, Usuario. Ruta: inline. Evidencia: `modulos::pruebas`; corregida la ficha única de Salud.
- [x] T6 (S1, S4) Sistema: Sincronización, Ajustes (datos, backup, importar, exportar, deshacer, módulos visibles), Notificaciones, Búsqueda global, tareas de inicio. Ruta: inline. Evidencia: `modulos::ajustes::tests`, `auth`, `backup_service`.
- [x] T7 (S1–S5) Cierre: pruebas por módulo, traducciones, clippy, fmt, arranque real de la app, README. Evidencia: 247 + 20 pruebas, clippy y fmt limpios, verificación independiente de S4 (L10).

## Log

- L1 (2026-12-15) Pedido original: "Completa todos los Modoulos Pendientes Utilizando GPUI, debe ser Ligero, Rapido, Seguro, Optimo y Performante."
- L2 Diseño: `trait Modulo` (pestañas, cargar, detalle, formulario, ejecutar) sin GPUI, sobre `&mut Database`; una única vista genérica lo dibuja. Textos: el español es la clave y `i18n::t` busca el inglés.
- L3 CodeGraph no disponible: exige raíz git y no se inicializa git sin pedirlo.
- L4 (2026-12-15) Cambios en el núcleo: `auth` (cambiar contraseña, eliminar perfil), `config` (`MIFUTBOL_HOME`), `backup_service::validar`, `simulacion_service::simular_al_azar`, reexportación de `jiff` en `domain/dates`.
- L5 Eliminar perfil quita la cuenta y conserva su base en el disco. El aviso de actualizaciones queda fuera: `actualizacion_service` apunta a las versiones de MiFutbolR.
- L6 Pruebas de ventana con `gpui-kit/test-support`, solo como dependencia de desarrollo: añade 49 paquetes a `Cargo.lock`, ninguno al ejecutable, y no cambia ninguna versión existente.
- L7 Defectos hallados por las pruebas y corregidos: Salud ofrecía crear una segunda ficha; una ficha en carga podía aparecer en otra pestaña; un formulario pedido podía abrirse en la pestaña equivocada.
- L8 Medición con 10.000 partidos (perfil de desarrollo): la pestaña más lenta, Estadísticas › Contexto, carga en 62 ms; el listado de Partidos, en 57 ms.
- L9 (2026-12-15) Revisión visual de la app real (español e inglés, claro y oscuro). Corregido: el tutorial se abría en cada ingreso; 34 valores de tablas sin inglés; las notas de 0 a 10 se dibujaban sobre la mayor del grupo (`Bloque::Escala`); avisos sobre los botones; contraste de encabezados y barras en el tema oscuro.
- L10 Verificación independiente de cuentas y copias (S4), dos fallos reproducidos y corregidos con prueba: restaurar, importar o compactar sin copia previa si el perfil solo tenía datos de módulos menores; importar de MiFutbolC sin copia previa. Por la misma causa, la copia automática diaria también cubre ahora esos módulos.
- L11 Un perfil nuevo no puede diferir de otro solo en mayúsculas: en Windows abriría el mismo archivo de datos sin contraseña. Los perfiles que ya existan así no cambian.
- L12 Sin corregir: las copias `_previa` no rotan.
- L13 Versión de entrega: ejecutable de 33 MB; ventana en 1,2 s (3,4 s la primera vez tras compilar); 67 MB de memoria con sesión iniciada; sin uso de procesador en reposo. Medido en un solo equipo con Windows 11.
- L14 Huecos de L12 y de red cerrados con pruebas, sin cambios en el código de la app: se restauran copias de las 21 versiones del esquema; se restaura 15 veces seguidas mientras las tareas de inicio escriben con otra conexión; Open-Meteo real responde lo esperado (prueba `#[ignore]`, a mano). La sincronización ya se probaba contra un servidor PocketBase simulado (`sync_service::tests`); no se probó contra uno real.
- L15 Fuera de este pedido, por no ser módulos: instalador, aviso de actualizaciones y prueba en Linux.
