# MiFutbolGPUI — Análisis de MiFutbolC para migrarlo a Rust + GPUI

| Campo | Valor |
|---|---|
| Proyecto origen | **MiFutbolC v4.7.0** (rama `master`, commit `969d094`) |
| Proyecto destino | **MiFutbolGPUI** (esta carpeta) |
| Stack destino | Rust 2024 + [GPUI](https://github.com/zed-industries/gpui) 0.3 + GPUI Component 1.0 + rusqlite |
| Fecha del análisis | 2026-12-14 |
| Plataformas | Windows 10/11 (principal) y Linux, igual que el origen |
| Para qué sirve este documento | Es la fuente de verdad para crear MiFutbolGPUI: qué hace hoy MiFutbolC, qué datos guarda, qué reglas cumple y cómo se traduce cada pieza a Rust + GPUI |

> Las citas `archivo:línea` y las rutas sin prefijo (`db.c`, `docs/ai-memory/`…) son de `..\MiFutbolC` en el commit indicado; `MiFutbolR/…` y `MiFutbolServidor/…` son carpetas hermanas de esta. Lo marcado como **Decisión abierta** necesita tu confirmación antes de escribir código.

---

## 0. Resumen: lo que hay que saber primero

### 0.1 Las cinco decisiones que guían todo

| # | Tema | Recomendación | Por qué |
|---|---|---|---|
| 1 | **Punto de partida** | **No empezar de cero.** Reutilizar el núcleo de `MiFutbolR` (`src/domain`, `src/db`, `src/services`, `src/util`, unas 32.500 líneas) como crate de librería y escribir solo la UI nueva en GPUI | Ese núcleo ya es Rust, ya porta MiFutbolC y tiene **0 referencias a ratatui/crossterm** (verificado con grep). Solo `src/ui` (49 archivos) y `src/app_*.rs` dependen de la terminal |
| 2 | **Base de datos** | Usar el **esquema de MiFutbolR** (migraciones `001`–`021`, dinero en centavos, fechas ISO) e importar las bases de MiFutbolC con su `legacy_import_service` | El esquema de MiFutbolC tiene deuda: `foreign_keys` apagado, dinero en `REAL`, columnas legado duplicadas (`tipo_cancha` texto + `tipo_cancha_codigo`) |
| 3 | **Sync** | Mantener el **contrato v2** (`MiFutbolServidor/CONTRATO_SYNC.md`) sin cambios | Lo comparten MiFutbolC, MiFutbolC#, MiFutbolMobile y MiFutbolR contra el mismo PocketBase |
| 4 | **UI** | Una ventana con **sidebar** de módulos + área de contenido; cada pantalla es una `Entity` de GPUI; listas grandes con `Table`/listas virtualizadas; formularios con `Form` + `Input` | Reemplaza el modelo "menú numerado + `input_int`" de la consola |
| 5 | **Trabajo pesado** | Consultas, exportaciones, sync, clima y backups en `cx.background_spawn`; el resultado vuelve a la vista con `cx.spawn` + `update` + `cx.notify()` | GPUI corre la UI en un solo hilo; bloquearlo congela la ventana |

### 0.2 Stack verificado (2026-12-14)

| Pieza | Versión | Cómo se verificó |
|---|---|---|
| `gpui` | 0.3.0 | `cargo search gpui` (crates.io) |
| `gpui_platform` | 0.3.0 | `cargo search gpui_platform` |
| `gpui-component` | 1.0.0 (fija `gpui = "=0.3.0"`) | `Cargo.toml` del crate descargado |
| `gpui-kit` | 1.0.0 (paraguas: gpui + gpui_platform + gpui-component + íconos Lucide) | `cargo info gpui-kit` |
| `rusqlite` | 0.41 (`bundled`, `backup`) | La usa MiFutbolR |
| Rust | 1.100.1 instalado | `rustc --version` |
| Windows | GPU con **Direct3D 11** (nivel 10.1 o superior) | Código de `gpui_renderer_d3d11` |

> **Compilación de prueba:** `gpui-kit 1.0` + `rusqlite 0.41` compila y abre su ventana en esta PC. Detalle en la sección [18. Prueba de compilación del stack](#18-prueba-de-compilación-del-stack).

### 0.3 Camino rápido para crear el proyecto

1. Decidir las [decisiones abiertas](#16-riesgos-y-decisiones-abiertas) (sobre todo D1 y D2).
2. Crear el workspace en esta carpeta con la estructura de la [sección 13.1](#131-estructura-del-workspace).
3. Mover (o referenciar) el núcleo de MiFutbolR al crate `mifutbol-core` y comprobar que `cargo test -p mifutbol-core` pasa sin la TUI.
4. Escribir la ventana base: `gpui_kit::application()` → `gpui_kit::init(cx)` → `open_window` con sidebar + Inicio.
5. Portar módulo por módulo según el [plan por fases](#15-plan-de-migración-por-fases), empezando por Partidos, Camisetas y Canchas.
6. Cerrar cada fase con su checklist de aceptación.

---

## 1. Panorama del origen

| Métrica | Valor |
|---|---|
| Lenguaje | C23 (GCC 14+), CMake + Ninja, MinGW en Windows |
| Código propio | **~93.600 líneas** en 84 `.c` + sus `.h` (sin `sqlite3.c`, `cJSON.c` ni `pdfgen.c`) |
| Vendored | SQLite 3.53.2 (amalgamation), cJSON, `pdfgen` (PDF propio) |
| Archivos más grandes | `utils.c` (5.937), `resumen_compartible.c` (5.889), `cancha.c` (3.787), `bienestar.c` (3.735), `db.c` (3.175), `carrera.c` (3.072) |
| Base de datos | Un archivo SQLite **por usuario**, ~74 tablas, `user_version = 17` |
| Menú principal | 25 módulos + Salir, filtrados por modo (Simple / Avanzado / Personalizado) |
| Idiomas | Español e inglés (`langs/es.json` 838 claves, `langs/en.json` 837) |
| Red | Open-Meteo (clima histórico), PocketBase (sync v2), GitHub Releases (actualizaciones). Todo por `curl.exe` como proceso hijo |
| Tests | 28 archivos `tests/test_*.c` (Unity), 267 `RUN_TEST` |
| CI | GitHub Actions: `ci.yml` (Windows + Ubuntu), `claude.yml`, `claude-code-review.yml`, `ai-pr.yml` |

### 1.1 Proyectos hermanos (contexto)

| Carpeta | Qué es | Relevancia para GPUI |
|---|---|---|
| `MiFutbolR/mifutbolr` | Port a Rust + ratatui (TUI), `mifutbol-rs` v0.1, edition 2024 | **Alta**: su núcleo se reutiliza (ver 0.1) |
| `MiFutbolServidor` | PocketBase + `CONTRATO_SYNC.md` + fixtures | **Alta**: contrato de sync y fixtures de compatibilidad |
| `MiFutbolC#` | Port a C# Windows Forms | Baja (referencia de UI de escritorio) |
| `MiFutbolIonic` | App móvil (MiFutbolMobile) | Baja |

---

## 2. Arquitectura del origen

```
main.c ─► menu.c (MenuItem[] numerados, run_menu)
             │
             ├─ Módulos de entidad: camiseta, cancha, botin, equipo, partido*, lesion, torneo, temporada…
             ├─ Analítica: estadisticas*, records_rankings, analisis, entrenador_ia, logros
             ├─ Import/Export: export*.c, import.c, export_pdf.c + pdfgen, export_ods.c (ODS/XLSX)
             ├─ Integraciones: openmeteo_client, clima_diferido, sync*, settings (updates)
             └─ Infra: utils.c (UI de consola, auth, input), estilo.c (ANSI), lang.c, undo.c, backup.c
                          │
                       db.c ─► sqlite3 *db (singleton global)
```

### 2.1 Patrones del origen y su traducción

| Patrón en C | Dónde | Traducción en Rust + GPUI |
|---|---|---|
| Conexión global `sqlite3 *db` | `db.h` | `Db` propio (`Arc<Mutex<rusqlite::Connection>>`) guardado como `Global` de GPUI o pasado a cada vista |
| Menú como *Command*: `MenuItem { opcion, texto, accion }` | `models.h` | `enum Pantalla` + sidebar; cada acción es un `Action` de GPUI o un `on_click` |
| `input_int`, `fgets`, `confirmar`, `pause_console` | `utils.c` | `Form` + `Input` / `NumberInput` / `Select` / `DatePicker`, `Dialog` de confirmación, `Notification` |
| Módulo por entidad con `menu_*()` + CRUD | `camiseta.c`, `cancha.c`… | Servicio en `mifutbol-core` + vista lista + vista formulario en la app |
| Estado global de ajustes `current_settings` | `settings.c:43` | `Global` de GPUI con los ajustes, leído en cada `render` |
| Colores ANSI, `ascii_art.h`, `ascii_charts.c` | `estilo.c` | `Theme` de gpui-component y gráficos `LineChart` / `BarChart` / `PieChart` |
| Logs a archivo por usuario | `db.c:156` | crate `tracing` o el `util/logging.rs` de MiFutbolR |
| Ganchos `#ifdef UNIT_TEST` | `sync_internal.h` | Traits inyectables (por ejemplo `trait Http`) y `#[cfg(test)]` |

### 2.2 Secuencia de arranque (`main.c`)

| Paso | C | GPUI |
|---|---|---|
| 1 | Lock de instancia única (solo Linux, `flock` en `$XDG_RUNTIME_DIR/mifutbolc.lock`) | `std::fs::File::try_lock` (Rust ≥ 1.89) en Windows y Linux |
| 2 | `estilo_iniciar()` | Cargar tema |
| 3 | `iniciar_sesion_multiusuario_local()` (elige perfil, pide contraseña) | Ventana de login antes de abrir la principal |
| 4 | `initialize_application()` (rutas, DB, migraciones, settings) | `Db::abrir(perfil)` + migraciones |
| 5 | `actualizacion_iniciar()` (buscar update en segundo plano) | `background_spawn` + aviso en la barra de estado |
| 6 | `carrera_notificar_modo_retro_inicio()` ("Hoy en tu historia") | `Notification` al abrir |
| 7 | `undo_init()` | Servicio de deshacer |
| 8 | `sincronizar_partidos_pendientes()` (import incremental desde el móvil) | Tarea en segundo plano |
| 9 | `sync_init_db()` + auto-sync si hay token | Tarea en segundo plano, con estado visible |
| 10 | `clima_diferido_init()` (clima pendiente de sesiones anteriores) | Tarea en segundo plano |
| 11 | `create_filtered_menu()` + `run_menu()` | Render de la ventana principal |
| 12 | `clima_diferido_finalizar()`, `db_close()` | `on_app_quit` / `Drop` |

---

## 3. Inventario funcional completo

### 3.1 Menú principal y visibilidad por modo

`settings.c:530-555`. **S** = visible en modo Simple, **A** = Avanzado, **P** = Personalizado (se activa por módulo en la tabla `custom_menus`).

| # | Módulo | S | A | P | Archivo principal |
|---|---|:-:|:-:|:-:|---|
| 1 | Calendario | ✔ | ✔ | ✔ | `calendario.c` |
| 2 | Camisetas | ✔ | ✔ | ✔ | `camiseta.c` |
| 3 | Canchas | ✔ | ✔ | ✔ | `cancha.c` |
| 4 | Botines | ✔ | ✔ | ✔ | `botin.c` |
| 5 | Equipos | | ✔ | ✔ | `equipo.c` |
| 6 | Partidos | ✔ | ✔ | ✔ | `partido*.c` |
| 7 | Lesiones | ✔ | ✔ | ✔ | `lesion.c` |
| 8 | Estadísticas | | ✔ | ✔ | `estadisticas*.c` |
| 9 | Logros | | ✔ | ✔ | `logros.c` |
| 10 | Financiamiento | | ✔ | ✔ | `financiamiento.c` |
| 11 | Torneos | | ✔ | | `torneo.c` |
| 12 | Temporada | | ✔ | ✔ | `temporada.c` |
| 13 | Análisis | | ✔ | ✔ | `analisis.c`, `entrenador_ia.c` |
| 14 | Bienestar | | ✔ | ✔ | `bienestar.c` |
| 15 | Carrera Futbolística | | ✔ | ✔ | `carrera.c`, `progresion.c` |
| 16 | Recordatorios | | ✔ | ✔ | `recordatorios.c` |
| 17 | Colecciones | | ✔ | ✔ | `colecciones.c`, `equipamiento_historial.c` |
| 18 | Records & Rankings | | ✔ | ✔ | `records_rankings.c` |
| 19 | Tiendas | | ✔ | ✔ | `tienda.c` |
| 20 | Referencias Multimedia | | ✔ | ✔ | `media.c` |
| 21 | Tutorial | ✔ | ✔ | ✔ | `tutorial.c` |
| 22 | Resumen Compartible | | ✔ | ✔ | `resumen_compartible.c` |
| 23 | Ranking Amigos | | ✔ | ✔ | `ranking_amigos.c` |
| 24 | Ajustes | siempre | | | `settings.c` |
| 25 | Sincronización (PocketBase) | siempre | | | `sync.c` |

En GPUI: el sidebar muestra solo los módulos visibles en el modo activo; cambiar de modo reconstruye el sidebar.

### 3.2 Submenús por módulo

Extraído automáticamente de todos los `MenuItem items[]` del código.

**Camisetas** — Crear · Listar · Modificar · Eliminar · Sortear (sortear / reiniciar sorteo) · Cargar imagen · Ver camiseta · Ajustes de imagen (configurar visor, probar visor, previsualizar en consola) · Ver información · Cargar información · Reactivar/Desactivar · Gráfico de uso.

**Canchas** — Crear · Listar · Modificar · Eliminar · Cargar imagen · Ver imagen · Ver información · Reactivar/Desactivar · Exportar información.

**Botines** — Crear · Listar · Modificar · Eliminar · Sortear (sortear / reiniciar) · Cargar imagen · Ver botín · Ajustes de imagen · Ver información · Cargar información · Reactivar/Desactivar · Fijar predeterminado.

**Equipos** — Crear (Fijo / Momentáneo: un solo equipo o local + visitante) · Listar · Modificar · Eliminar · Cargar imagen · Ver imagen · Reactivar/Desactivar.

**Partidos** — Crear · Listar · Modificar · Eliminar · Simular con equipos guardados · Favoritos · Etiquetas (tags) · Obtener clima histórico · Últimos (último partido, última victoria, derrota, empate, gol, asistencia). Búsqueda por camiseta, goles, asistencias, cancha o tag.
- *Modificar*: Cancha · Fecha y hora · Goles · Asistencias · Resultado · Diferencia de gol · Camiseta · Clima · Día · Comentario · Precio · Botín · Atajaste todo el partido · Modificar todo.
  - *Rendimiento y estado*: rendimiento general, cansancio, estado de ánimo, minutos, intensidad, dolor físico, rating técnico / físico / mental.
  - *Detalle ampliado*: tipo de carga, rival, tipo de rival, posición, estado de cancha, condición de cancha (texto), marcador global, fútbol, tarjeta, goles en contra, temperatura, arbitraje (1–5 y texto), eventos clave, lo mejor, qué mejorar, tags, detalle de goles, detalle de asistencias.

**Lesiones** — Crear · Listar · Modificar (tipo, descripción, fecha, camiseta, estado, partido, todo) · Eliminar · Estadísticas · Diferencias entre lesiones · Actualizar estados.

**Estadísticas**
- *Generales*: generales, por mes, por año, Records & Rankings, tabla de posiciones global.
- *Partidos*: total, cansancio alto, atípicos, exigentes bien rendidos, fáciles mal rendidos.
- *Goles*: promedio, por clima, por día, cansancio alto vs bajo, por estado de ánimo, goles vs rendimiento, efectividad.
- *Asistencias*: promedio, por clima, por día, por ánimo, asistencias vs cansancio.
- *Rendimiento* (21 vistas): promedio, por clima, mejor/peor clima, mejor/peor día, por día, por cansancio, caída por cansancio acumulado, por ánimo, ánimo ideal, consistencia, dependencia del contexto, impacto del cansancio, impacto del ánimo, por intensidad, por dolor, por arbitraje, por temperatura, tendencia (sparkline), por condiciones reales (Open-Meteo).
- *Canchas*: resumen, más/menos usadas, rendimiento por cancha, G+A por cancha, por tipo, por superficie, techadas vs descubiertas, por localidad, por franja horaria.
- *Reportes automáticos*: configurar (crear, listar, habilitar, deshabilitar), generar (HTML general, TXT de rendimiento), ver generados.
- *Filtros avanzados*: búsqueda por filtros, estadísticas filtradas.

**Logros** — Todos · Completados · En progreso · No completados. Catálogo en `logros.c:150-260`: rachas, series de 5 niveles (Novato, Promedio, Experto…) de goles, asistencias, partidos, victorias, empates, derrotas, rendimiento, ánimo, canchas exploradas, hat-tricks, contexto (gol en victoria, asistencia en derrota…).

**Financiamiento** — Agregar · Listar · Modificar · Eliminar transacción · Resumen financiero · Balance general de gastos · Exportar · Presupuestos mensuales (configurar, ver estado, alertas de gasto).

**Torneos** — Crear · Listar · Modificar · Eliminar · Administrar (fixture, resultados, tabla, fases).

**Temporada** — Crear · Listar · Modificar · Eliminar · Administrar (fases, fatiga, evolución, resúmenes) · Comparar temporadas.

**Análisis** — Análisis básico · Comparador avanzado (camisetas, torneos, períodos, condiciones) · Entrenador IA (consejos, historial, evaluar decisión, nivel de intervención, predecir resultado, formación óptima, alertas, descanso, puntos débiles) · Química entre jugadores (mejor combinación + CRUD de estadísticas por jugador) · Evolución temporal (goles, asistencias y rendimiento mensual, mejor/peor mes, inicio vs fin de año, meses fríos vs cálidos, progreso total).

> El "Entrenador IA" es **heurístico local** (reglas sobre tus datos, tablas `consejos_historial` y `ia_config`); no llama a ningún modelo externo.

**Bienestar**
- *Planificación personal*: objetivos (crear, listar, cambiar estado), planes de entrenamiento.
- *Mentalidad y hábitos*: registrar, ver, modificar, eliminar hábitos diarios.
- *Entrenamiento*: registrar, listar, marcar omitido, ejercicios, asociar ejercicio, entrenamiento vs rendimiento, alertas de intensidad, imagen del menú.
- *Alimentación*: comidas, días nutricionales, alimentación vs rendimiento, flag "comiste mal antes del partido", estadísticas.
- *Asistente de entrenamientos*: generar rutina personalizada, historial de recomendaciones.
- *Mental*: sesiones (CRUD), antes/después de partidos, tendencias.
- *Informe personal mensual (PDF)*.
- *Salud*: perfil, controles médicos (CRUD), archivos adjuntos a controles.

**Carrera Futbolística** — Resumen · Ficha de identidad · Perfil dinámico · Partidos que marcaron (hitos) · Timeline · Hall of Fame · Resumen narrativo automático · Modo Retro "Hoy en tu historia" · Estadísticas por temporada · Logros de carrera · Entrenamiento y progresión (planes y progresión por jugador).

**Recordatorios** — Listar · Agregar · Editar · Eliminar · Filtrar por temática · Exportar · Importar · Agenda (partidos + recordatorios) · Verificar recurrentes (diario, semanal, mensual).

**Colecciones** — Ítems de inventario (crear, listar, filtrar) · Sincronizar camisetas al inventario · Colecciones (crear, listar, agregar/quitar ítem, ver ítems) · Backup JSON (exportar/importar) · Historial de equipamiento (CRUD + estadísticas).

**Records & Rankings** — Récord de goles · de asistencias · mejor/peor combinación cancha + camiseta · mejor/peor temporada · mejor/peor rendimiento · mejor G+A · partidos sin goles · sin asistencias · mejor racha goleadora · peor racha · partidos consecutivos anotando · Top 5 · ranking de camisetas.

**Tiendas** — CRUD de tiendas (contacto, redes, qué venden, envío, MercadoPago, rating, favorita).

**Referencias Multimedia** — Nueva referencia · Listar · Filtrar por tipo · Editar · Eliminar (URLs y títulos asociados a partidos).

**Tutorial** — Iniciar · Ver paso específico · Reiniciar.

**Resumen Compartible** — Resumen HTML · Markdown · Estadísticas destacadas · Mejor temporada · Resumen anual (TXT, HTML, PDF o los tres).

**Ranking Amigos** — CRUD de amigos · Ver ranking · Comparar conmigo.

**Ajustes** — Tema (8) · Idioma (ES/EN) · Accesibilidad (tamaño de texto, alto contraste, normal, colores sí/no, color de acento) · Usuario (ver/editar nombre visible, agregar usuario local, cambiar/quitar contraseña, eliminar cuenta) · Ver configuración · Restablecer · Modo (Simple/Avanzado/Personalizado) · Exportar · Importar · Exportar ODS/XLSX · Búsqueda global · Actualizaciones · Backup y restauración · Integridad de la BD · Deshacer · Notificaciones.
- *Exportar*: camisetas, partidos (todos, más goles, más asistencias, menos goles reciente, menos asistencias reciente), lesiones, estadísticas, análisis, estadísticas generales (generales, por mes, por año, records), análisis avanzado, equipos, temporadas, torneos, bienestar, carrera, colecciones, recordatorios, calendario, base de datos, exportar todo (CSV, JSON, Markdown, PDF total, XLSX), **exportar para MiFutbolMobile**.
- *Exportar ODS / XLSX*: partidos, equipos, canchas, camisetas, lesiones, torneos.
- *Importar*: desde JSON, TXT, CSV o HTML (camisetas, partidos, lesiones, estadísticas, todo), importación rápida JSON/CSV, desde otra `.db`, sincronización con el móvil (ahora, ruta, automática).
- *Backup*: crear, listar, restaurar, eliminar, auto-backup (configurar, estado, desactivar), importar DB externa (PC/móvil).
- *Integridad*: verificar, verificación rápida, `VACUUM`, `ANALYZE`, reparar, información de la BD.
- *Notificaciones*: todas, no leídas, crear, marcar leída(s), eliminar, alertas de lesiones, financieras, torneos por vencer, cumpleaños.

**Sincronización (PocketBase)** — Configurar servidor · Iniciar sesión · Sincronizar ahora · Subir todo (canchas, camisetas, botines, partidos) · Estado y pendientes · Resolver conflictos · Auto-sync al iniciar · Cerrar sesión.

### 3.3 Qué funciones de consola desaparecen o cambian

| En consola | En GPUI |
|---|---|
| Visor externo de imágenes (`settings.image_viewer`) y "previsualizar en consola" | Imagen nativa con `img()` dentro de la ficha; el visor externo queda como opción "Abrir con…" |
| Tamaño de fuente con `SetCurrentConsoleFontEx` | Escala de texto del tema |
| Paginación manual (`partido_listado_config.partidos_por_pagina`) | Lista virtualizada con scroll; la tabla `partido_listado_config` deja de hacer falta |
| Gráficos ASCII y sparklines | `LineChart`, `BarChart`, `PieChart` de gpui-component |
| Tutorial paso a paso de consola | Onboarding de primera ejecución (decidir alcance) |
| Pausas `pause_console()` | `Notification` (toast) |

---

## 4. Modelo de datos

### 4.1 Ubicación de los archivos

| Qué | Windows | Linux |
|---|---|---|
| Base del perfil | `%LOCALAPPDATA%\MiFutbolC\data\mifutbol_<usuario>.db` (sin perfil: `mifutbol.db`) | `./data/mifutbol_<usuario>.db` |
| Log del perfil | Misma carpeta, `mifutbol_<usuario>.log` | `./data/` |
| Usuarios locales | `%LOCALAPPDATA%\MiFutbolC\data\users.db` (tabla `local_users`) | `./data/users.db` |
| Exportaciones / Importaciones / Imágenes / Backups | `Documentos\MiFutbolC\{Exportaciones,Importaciones,Imagenes,Backups}` | `./Exportaciones`, `./Importaciones`, `./Imagenes`, `./Backups` |

El nombre de usuario se sanea para usarlo en el nombre de archivo (`db.c:46`, `db.c:500`). En Rust: crate `directories` (ya lo usa MiFutbolR) con `ProjectDirs` y `UserDirs::document_dir()`.

### 4.2 Configuración de SQLite

`db.c:609`: `busy_timeout = 5000`, `journal_mode = WAL`, `synchronous = NORMAL`, `temp_store = MEMORY`, `cache_size = -32768` (32 MB), `mmap_size = 268435456` (256 MB), `journal_size_limit = 4 MB`, `cache_spill = OFF`, `automatic_index = ON`.

> ⚠ **`foreign_keys` está apagado** en MiFutbolC (`camiseta.c:668`): los borrados en cascada se hacen a mano. Compilación con `SQLITE_OMIT_JSON1`, `SQLITE_OMIT_LOAD_EXTENSION` (CMakeLists.txt:89). En Rust activar `PRAGMA foreign_keys = ON` y correr `foreign_key_check` al importar datos legado.

### 4.3 Migraciones del origen

Versionado con `PRAGMA user_version` (`db.c:671`): 1 esquema base · 2 columnas de camiseta · 3 de cancha · 4 de partido · 5 índices · 6 cancha con grabación · 7 índices extra · 8 índices de rendimiento · 9–10 `atajaste_todo_el_partido` (y su corrección a tri-estado) · 11 clima real en partido · 12 botín · 13 marcador en cancha · 14 diferencia de gol · 15 botín sorteado · 16 borra columnas de música en `settings` · 17 borra tablas de módulos eliminados. **Actual: 17.** Además, `sync_entidades.c:495` agrega columnas de sync de forma idempotente (`ALTER TABLE … ADD COLUMN` si falta).

### 4.4 Tablas por dominio

Esquema base en `db.c:890-1569`; el resto se crea en el módulo indicado.

| Dominio | Tablas |
|---|---|
| **Equipamiento** | `camiseta`, `botin`, `equipamiento_historial`, `inventario_item`, `coleccion`, `coleccion_inventario` |
| **Canchas** | `cancha` |
| **Partidos** | `partido`, `partido_meta` (favorito), `partido_tag`, `partido_id_secuencia`, `partido_clima_pendiente` (`clima_diferido.c`), `partido_listado_config` (`partido_listado.c`) |
| **Equipos y jugadores** | `equipo`, `jugador`, `quimica_jugador_estadistica` (`analisis.c`) |
| **Lesiones** | `lesion` |
| **Torneos** | `torneo`, `equipo_torneo`, `equipo_torneo_nombre`, `partido_torneo`, `equipo_torneo_estadisticas`, `jugador_estadisticas`, `equipo_historial`, `torneo_fases`, `equipo_fase` |
| **Temporadas** | `temporada`, `temporada_fase`, `torneo_temporada`, `equipo_temporada_fatiga`, `jugador_temporada_fatiga`, `equipo_temporada_evolucion`, `temporada_resumen`, `mensual_resumen` |
| **Finanzas** | `financiamiento`, `presupuesto_mensual` |
| **Bienestar** | `bienestar_objetivo`, `bienestar_plan_entrenamiento`, `bienestar_entrenamiento`, `bienestar_ejercicio`, `bienestar_entrenamiento_ejercicio`, `bienestar_habito`, `bienestar_comida`, `bienestar_dia_nutricional`, `bienestar_sesion_mental`, `bienestar_salud` (fila única), `bienestar_control_medico`, `bienestar_estudio_archivo`, `bienestar_recomendacion`, `bienestar_menu_imagen` |
| **Carrera** | `carrera_identidad` (fila única), `carrera_partido_hito`, `carrera_resumen_narrativo`, `entrenamiento_plan`, `progresion_jugador` |
| **Análisis / IA** | `comparacion_historial`, `consejos_historial`, `perfil_usuario_ia`, `ia_config` (`entrenador_ia.c`) |
| **Otros módulos** | `amigo`, `tienda` (`tienda.c`), `media`, `notificacion`, `reporte_config`, `reporte_generado`, `estadistica` (`import.c`) |
| **Sistema** | `settings`, `custom_menus`, `backup_config`, `usuario` |
| **Sync** | `sync_config` (clave/valor), `sync_dirty` (cola), `sync_conflicto`, `sync_tombstones` (`sync_queue.c:70`) |
| **Fuera de la base** | `local_users` en `users.db`; recordatorios en `Importaciones/recordatorios.json`; historial de deshacer en `Exportaciones/undo_history.json` |

### 4.5 Entidades principales (columnas)

**`partido`** (la tabla central)

| Grupo | Columnas |
|---|---|
| Identidad | `id` (estable, no se reutiliza), `uuid`, `fecha_hora` (`YYYY-MM-DD HH:MM:SS` local), `mes_anio` (`YYYY-MM`, derivada), `dia` (franja, derivada) |
| Relaciones | `cancha_id` (NOT NULL), `camiseta_id` (NOT NULL), `botin_id` (nullable) |
| Números del usuario | `goles`, `asistencias`, `goles_en_contra`, `minutos_jugados` |
| Resultado | `resultado` (0–3), `goles_equipo` / `goles_rival` (−1 = sin dato), `diferencia_gol`, `atajaste_todo_el_partido` (tri-estado) |
| Contexto | `tipo_partido` (1–3), `rival_nombre`, `tipo_rival`, `formato_partido` ("Futbol N"), `posicion_jugada`, `tarjeta` (1–3), `estado_cancha` (1–5), `condicion_cancha`, `arbitraje`, `arbitraje_score` (0–5) |
| Escalas 1–10 | `rendimiento_general`, `cansancio`, `estado_animo`, `intensidad`, `esfuerzo_percibido`, `rating_tecnico`, `rating_fisico`, `rating_mental`; `dolor_fisico` (0–3) |
| Clima | `clima` (1–12), `temperatura_c`, `apparent_temp_c`, `precip_mm`, `wind_kmh`, `weather_code`, `clima_json` |
| Textos | `comentario_personal`, `lo_mejor`, `que_mejorar`, `eventos_clave`, `tags`, `goles_detalle`, `asistencias_detalle` |
| Dinero | `precio` (pesos enteros; el contrato v2 lo envía como `precio_centavos`) |
| Sync | `actualizado_en`, `sync_base`, `sync_payload`, `remoto_id`, `favorito` |

**`camiseta`**: `nombre`, colores principal/secundario, `marca`, `modelo`, `temporada`, `estado_fisico`, `fecha_compra`, `costo_centavos`, `observaciones`, `proveedor`, `fue_regalo`, `regalo_de`, `imagen_ruta`, `sorteada`, `activa` + `creado_en` + columnas de sync.

**`botin`**: `nombre`, `marca`, `modelo`, `talla`, `superficie`, `estado_fisico`, `fecha_compra`, `costo_centavos`, `imagen_ruta`, `predeterminado`, `sorteada`, `activa` + `creado_en` + sync.

**`cancha`**: `nombre`, `telefono`, `direccion` (+ `direccion_calle`, `direccion_zona`), `localidad`, `latitud`, `longitud`, `tipo_cancha_codigo` (máscara), `superficie_codigo` (máscara), `techada_estado_codigo`, `tiene_iluminacion`, `horario_apertura_min` / `horario_cierre_min` (minutos desde 00:00, −1 = sin dato), `precio_hora_dia_centavos`, `precio_hora_noche_centavos`, servicios (`tiene_vestuarios`, `tiene_duchas`, `tiene_buffet`, `tiene_estacionamiento`, `tiene_grabacion`, `tiene_marcador` tri-estado), `cantidad_canchas`, `estado`, `descripcion`, `contacto_alt`, `imagen_ruta`, `activa` + sync. Columnas legado duplicadas en texto: `tipo_cancha`, `superficie`, `techada_estado`, `precio_hora`, `horario`.

**`financiamiento`**: `fecha`, `tipo` (0 ingreso / 1 gasto), `categoria` (0–7), `descripcion`, `monto` (**REAL**), `item_especifico` (texto que enlaza con el partido, ver regla R7).

**`lesion`**: `jugador`, `tipo`, `descripcion`, `fecha`, `camiseta_id`, `estado` ('Activa'…). Se puede asociar a un partido.

**`equipo`** / **`jugador`**: `equipo { nombre, tipo (FIJO/MOMENTANEO), tipo_futbol, num_jugadores, partido_id, activa, imagen_ruta }`, `jugador { equipo_id, nombre, numero, posicion (0–3), es_capitan }`.

### 4.6 Enums y códigos

| Campo | Códigos |
|---|---|
| `resultado` | 0 sin definir · 1 victoria · 2 empate · 3 derrota |
| `tipo_partido` | 1 amistoso · 2 torneo · 3 entrenamiento |
| `tarjeta` | 1 ninguna · 2 amarilla · 3 roja |
| `estado_cancha` (partido) | 1 excelente · 2 buena · 3 regular · 4 mala · 5 pésima |
| `clima` | 1 despejado · 2 nublado · 3 lluvia · 4 ventoso · 5 mucho calor · 6 mucho frío · 7 frío · 8 calor · 9 llovizna leve · 10 lluvia moderada · 11 lluvia fuerte · 12 cancha inundada |
| `dia` (franja) | 1 madrugada · 2 mañana · 3 mediodía · 4 tarde · 5 atardecer · 6 noche |
| `formato_partido` | 5, 7, 8, 11 (texto local "Futbol N") |
| `tipo_cancha_codigo` / `superficie_codigo` | Código simple o base + máscara de bits (1000 / 2000 + bits) — ver `CONTRATO_SYNC.md` §3.8–3.9 |
| `techada_estado_codigo` | 1 sí · 0 no · 2 no sé |
| Tri-estados (`tiene_marcador`, `atajaste_todo_el_partido`) | 0 no especificado · 1 sí · 2 no |
| `Posicion` (jugador) | 0 arquero · 1 defensor · 2 mediocampista · 3 delantero |
| `TipoFutbol` (equipo) | 0 F5 · 1 F7 · 2 F8 · 3 F11 |
| `TipoTorneos` | ida y vuelta · solo ida · eliminación directa · grupos + eliminación |
| `FormatoTorneos` | round robin, mini grupo con final, liga simple, liga doble, grupos con final, copa simple, grupos + eliminación, copa con repechaje, liga grande, múltiples grupos, eliminación por fases |
| `TipoFaseTemporada` | pretemporada · regular · postemporada |
| `CategoriaFinanciera` | 0 transporte · 1 equipamiento · 2 cuotas · 3 torneos · 4 arbitraje · **5 canchas** · 6 medicina · 7 otros |
| Ajustes | tema 0–7 (claro, oscuro, azul, verde, rojo, violeta, clásico, alto contraste) · idioma 0 ES / 1 EN · modo 0 simple / 1 avanzado / 2 personalizado · texto 0–2 · acento |

En Rust, cada uno es un `enum` con `TryFrom<i64>` y `as_str()` para el texto canónico del contrato (MiFutbolR ya los tiene en `src/domain/`).

---

## 5. Reglas de negocio

Cada regla debe tener su test en el crate de dominio.

| # | Regla | Fuente |
|---|---|---|
| R1 | **Prerrequisitos:** no se crea un partido sin al menos una cancha activa y una camiseta activa | `verificar_prerrequisitos_partido` (`partido.c:481`, llamado en `partido.c:1836`) |
| R2 | **Modalidades de carga:** amistoso, formal (torneo) y entrenamiento piden campos distintos; el rival solo aplica a torneo | `partido.c:1841-1860` |
| R3 | **Franja horaria (`dia`) derivada de la hora y del mes**: <6 madrugada, <12 mañana, <15 mediodía; tarde y atardecer dependen de la estación (abr–ago: tarde <17, atardecer <19; mar/sep/oct: 18/20; nov–feb: 19/21); el resto noche. Si la hora no se entiende, se usa la fecha/hora actual | `partido.c:112-174`, `partido.c:1870-1882` |
| R4 | **IDs de partido estables:** nunca se reutilizan; `partido_id_secuencia` guarda el mayor id que existió (trigger al borrar). El id se calcula dentro de `BEGIN IMMEDIATE` | `db.c:1554-1566`, `partido.c:1886-1897` |
| R5 | **Campos derivados**: cambiar resultado → signo de `diferencia_gol`; fecha → `dia` y `mes_anio`; precio → gasto en Finanzas; fecha o cancha → volver a pedir el clima; cantidad de goles → `goles_detalle` | `docs/ai-memory/recurring-bugs.md` |
| R6 | **Precio → gasto:** si `precio > 0` se crea **un** gasto (tipo GASTO, categoría CANCHAS = 5, "Pago por alquiler de cancha") en la misma transacción | `partido.c:1632-1725` |
| R7 | **Vínculo partido ↔ gasto** por texto en `item_especifico`: `"(<id> \|Cancha:… \|Fecha:… \| G:n A:n \|Camiseta:… \| <resultado>)"` o el respaldo `"Partido ID: <id>"`. Buscar con delimitador (un `LIKE 'N%'` confunde el 1 con el 10) | `partido_buscar_transaccion` (`partido.c:1596`) |
| R8 | **Borrar un partido** borra sus filas dependientes en una transacción; el gasto solo si el usuario lo confirma; los demás ids no cambian | `partido.c:1936-1992` |
| R9 | **Clima diferido:** al crear un partido (modo distinto de Simple y cancha con coordenadas) se encola en `partido_clima_pendiente` y se completa en segundo plano; sobrevive a reinicios; cuenta intentos | `partido.c:1899-1905`, `clima_diferido.c` |
| R10 | **Bajas lógicas:** camisetas, canchas, botines y equipos se activan/desactivan (`activa`); con historial no se borran (si el borrado falla por FK, se desactiva) | `CONTRATO_SYNC.md` regla 9 |
| R11 | **Sorteo justo** de camiseta y botín: sin repetir hasta agotar (`sorteada`), reinicio automático o manual | `camiseta.c`, `botin.c` |
| R12 | **Predeterminados:** un solo botín predeterminado (`settings.botin_predeterminado` / `botin.predeterminado`) para precargar el próximo partido | `botin.c` |
| R13 | **Filas "Sin cancha" / "Sin camiseta":** existen para satisfacer FKs NOT NULL cuando la relación remota aún no llegó; nunca se suben al servidor | `sync_entidades.c` (`Entidad.sin_nombre`) |
| R14 | **Logros** se calculan desde los datos (no se guardan); series de 5 niveles por métrica | `logros.c:138-260` |
| R15 | **Presupuesto mensual** por `mes_anio` con límite de gasto y alertas | `financiamiento.c:563-622` |
| R16 | **Recordatorios recurrentes** (diario, semanal, mensual) hasta `fecha_fin` | `recordatorios.c:20-45` |
| R17 | **Deshacer:** últimas 50 operaciones (crear, modificar, borrar) con snapshot JSON antes/después | `undo.h` |
| R18 | **Backup automático** antes de importar o restaurar; no se pisa un backup bueno con una base vacía | `db.c:2499-2504`, `db_tiene_datos_usuario` (`db.c:2410`) |

---

## 6. Integraciones externas

| Servicio | Uso en C | Equivalente en Rust |
|---|---|---|
| **Open-Meteo Archive** `https://archive-api.open-meteo.com/v1/archive` | `latitude`, `longitude`, `start_date`, `end_date`, `daily=sunrise,sunset`, `hourly=temperature_2m,apparent_temperature,precipitation,weather_code,wind_speed_10m` (`openmeteo_client.c:255-266`). Rechaza fechas futuras. El `weather_code` del partido es la **moda** de las horas consideradas (`openmeteo_client.c:185`) | `ureq` (ya en MiFutbolR) dentro de `background_spawn`; `serde_json` para parsear |
| **PocketBase (sync v2)** | `sync.c`, `sync_entidades.c`, `sync_queue.c`, `sync_http.c` | Ver sección 7 |
| **GitHub Releases** `api.github.com/repos/thomashamer3/MiFutbolC/releases/latest` | Busca actualizaciones al arrancar (`settings.c:36`, `settings.c:1673`) | Mismo endpoint con el repo nuevo; aviso no bloqueante |
| **`curl.exe`** | Todo HTTP se hace lanzando `curl.exe` y leyendo su salida; el body va por archivo temporal (`sync_http.c:239`) | Desaparece: cliente HTTP nativo (`ureq` con `rustls`) |

---

## 7. Sincronización (contrato v2)

Documento canónico: **`MiFutbolServidor/CONTRATO_SYNC.md`** (645 líneas) + `fixtures/*.json`. Resumen para implementar:

1. **Colecciones**: `canchas_sync`, `camisetas_sync`, `botines_sync`, `partidos_sync`. El cliente envía solo `uuid`, `owner`, `deleted`, `updated_at_client`, `schema_version = 2` y `payload`.
2. **Marcas de tiempo** `YYYY-MM-DDTHH:MM:SS.sssZ` (UTC, con ms y `Z`), generadas **al modificar la fila** (triggers), no al subir.
3. **`fecha_hora` del partido** viaja como hora local sin zona `YYYY-MM-DDTHH:MM`.
4. **Payload**: `snake_case`, enums como texto canónico, dinero en `_centavos`, tri-estados `true`/`false`/`null`, relaciones por `*_uuid`. Nunca viajan ids locales.
5. **Claves desconocidas se preservan** en `sync_payload` y rige la **regla de no degradar**. Test de compatibilidad: `serializar(parsear(F), preservado = F.payload) == F.payload` para cada fixture.
6. **Bajada por cursor** (`updated`, `id`), `perPage=200`, página siempre 1.
7. **Orden**: primero bajar todo, después subir todo; entidades en orden cancha → camiseta → botín → partido.
8. **Conflicto** con `sync_base`: si hay cambio local pendiente y el remoto trae otro `updated_at_client`, se registra en `sync_conflicto` y no se toca la fila. Sin pendiente gana el mayor `updated_at_client` (LWW).
9. **Borrados** = lápida (`deleted = true`, `payload = {}`); nadie llama a `DELETE`. Aplicar lo remoto nunca encola cambios locales (`sync_config.aplicando = '1'` desactiva los triggers).
10. **Relaciones solo por uuid**; si falta la entidad, queda pendiente y se resuelve en otra corrida.

Implementación en C: cola `sync_dirty` llenada por triggers `trg_<tabla>_sync_insert/update/delete` (`sync_entidades.c:431-474`), cada sync empieza con `auth-refresh`, el token se guarda en `sync_config`. MiFutbolR ya implementa v2 (commits `99a9cbe` y `9627109`): **reutilizar su `sync_service.rs`** y correr los fixtures del servidor como test.

---

## 8. Seguridad

| Tema | MiFutbolC | Mantener en GPUI |
|---|---|---|
| Perfiles locales | `users.db` → `local_users(username UNIQUE, password_salt, password_hash)`; una base por perfil | Igual |
| Hash de contraseña | **PBKDF2-HMAC-SHA256, 600.000 iteraciones**, sal de 16 bytes en hex, formato `pbkdf2-sha256$<iter>$<64 hex>` (`utils.c:195-262`) | Crates `pbkdf2` + `sha2`, mismo formato para poder leer `users.db` existentes |
| Hashes viejos | FNV-1a de dos pasadas; se verifican y se **re-hashean** a PBKDF2 al entrar (`auth_password_matches(…, &rehash)`) | Soportar la verificación legado + re-hash |
| Comparación | En tiempo constante (`utils.c:253`) | `subtle::ConstantTimeEq` o comparación manual equivalente |
| Borrado de secretos | `secure_zero` | `zeroize` |
| Instancia única | Lock de archivo (solo Linux) | `File::try_lock` en ambos sistemas |
| URLs del sync | Solo `http(s)`; ids validados (alfanumérico + `-`) antes de ir a la URL; URL-encoding RFC 3986 | `url` crate + misma validación |
| Escritura segura | Copias atómicas, JSON atómicos, import de DB externa validada (`db_restaurar_desde_archivo` con resultados tipados) | Escribir a temporal + `rename`; `rusqlite::backup` para copiar/restaurar |

> La contraseña de perfil es una **barrera de UI**, no cifra la base.

---

## 9. Archivos, importación y exportación

| Formato | Exporta | Importa | Notas |
|---|:-:|:-:|---|
| CSV | ✔ | ✔ | Por entidad y "todo" |
| TXT | ✔ | ✔ | |
| JSON | ✔ | ✔ | cJSON; "todo" rápido; backup de colecciones; `mifutbolmobile_import.json` para el móvil |
| HTML | ✔ | ✔ | Reportes y resúmenes compartibles |
| Markdown | ✔ | | Exportar todo y resumen compartible |
| PDF | ✔ | | Generador propio `pdfgen.c` (informe total, bienestar mensual, resumen anual) |
| ODS / XLSX | ✔ | | Escritos a mano (ZIP + XML) en `export_ods.c` |
| `.db` | ✔ | ✔ | Backup / restauración / importar DB de otra PC o del móvil |
| Sync móvil por archivo | | ✔ | `Importaciones/partidos.json` al abrir (`import.c:1254`) |

En Rust: reutilizar `util/ods.rs`, `util/xlsx.rs`, `util/zip.rs`, `util/pdf.rs` de MiFutbolR (alternativas de crates: `rust_xlsxwriter`, `printpdf`, `csv`). Los diálogos de archivo pasan a `rfd` (selector nativo) en lugar de escribir rutas.

---

## 10. Internacionalización, temas y accesibilidad

- `lang.c` carga `langs/es.json` / `langs/en.json` (≈838 claves) con `tr(key)` / `get_text(key)`. Muchos textos siguen escritos directo en el código (por ejemplo, los submenús de Camisetas). **En GPUI**: un único catálogo (MiFutbolR tiene `src/i18n.rs`) y ningún texto de UI fuera de él.
- 8 temas, 3 tamaños de texto, color de acento, colores on/off. **En GPUI**: `Theme` / `ThemeMode` de gpui-component (claro/oscuro) + acento; el alto contraste como tema propio.
- La consola convierte UTF-8 con `LC_CTYPE="C"` para evitar doble traducción en Windows; en GPUI el texto es Unicode nativo y desaparece ese problema.

---

## 11. Calidad: tests y CI del origen

- **Unity** (`tests/unity`), un ejecutable por `tests/test_*.c`, descubierto por CMake. `tests/test_db_fixture.h` crea un perfil de prueba y borra la base al terminar.
- Áreas cubiertas: backup, borrados, botín, calendario, camiseta, cancha, clima diferido, integridad, equipo, estadísticas de canchas y clima, estilo, importación, lesión, modificar partido (EOF, guardado, UX), Open-Meteo, partido, contraseña, resúmenes (anual, compartible, general), sync, temporada, torneo, utils.
- CI en Windows (MinGW) y Ubuntu; SonarCloud y CodeFactor como análisis externo.

**En Rust:**

| Nivel | Qué | Herramienta |
|---|---|---|
| Dominio | Reglas R1–R18, enums ↔ texto canónico | `cargo test` puro, sin base |
| Repositorios | Consultas contra SQLite en memoria o `tempfile` | `rusqlite` + `tempfile` |
| Caracterización | Mismos datos de entrada → mismas estadísticas que MiFutbolC (base de ejemplo importada) | Fixtures `.db` + snapshots (`pretty_assertions`) |
| Sync | Fixtures de `MiFutbolServidor/fixtures` (ida y vuelta sin degradar) | Test de integración |
| UI | Vistas con `TestAppContext` de GPUI (feature `test-support`) | `gpui` test-support |
| CI | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` en Windows y Ubuntu | GitHub Actions |

---

## 12. Lecciones del origen que Rust debe resolver por diseño

| Bug recurrente en C (`docs/ai-memory/recurring-bugs.md`) | Cómo se evita en Rust + GPUI |
|---|---|
| Bucles infinitos con EOF en `input_int` | No hay entrada por consola: formularios con validación |
| Rango 0,0 como "sin validar" / `fgets` sin validar | Tipos validados al construir (`Goles::new(u16)`, `FechaHora::parse`) |
| `sqlite3_step` sin revisar | `rusqlite` devuelve `Result`; verificar `changes() > 0` en UPDATE/DELETE por id |
| `sqlite3_errmsg` pisado por el ROLLBACK | `Transaction` de rusqlite: el error se captura antes del rollback automático en `Drop` |
| Borrados que deben ir juntos (partido + gasto) | `conn.transaction()` / `savepoint()` |
| `memset` que deja campos en 0 al "Modificar todo" | Structs completos con `Default` explícito; el formulario parte del registro existente |
| Campo cambiado sin actualizar sus derivados (R5) | Un único `PartidoService::actualizar` que recalcula derivados; prohibido escribir columnas sueltas desde la UI |
| Categoría financiera por número mágico | `enum CategoriaFinanciera` en todo el código |
| Header propio con nombre de header del sistema | No aplica en Rust (módulos con espacio de nombres) |

---

## 13. Arquitectura destino

### 13.1 Estructura del workspace

```
MiFutbolGPUI/
├─ Cargo.toml                 # [workspace] members = ["crates/*"]
├─ crates/
│  ├─ mifutbol-core/          # Sin dependencias de UI
│  │  ├─ src/domain/          # Modelos, enums, validaciones, reglas puras (R1–R18)
│  │  ├─ src/db/              # Conexión, migraciones, repositorios (rusqlite)
│  │  ├─ src/services/        # Casos de uso: partido, camiseta, estadísticas, sync, clima, backup…
│  │  ├─ src/util/            # pdf, ods, xlsx, zip, logging, texto
│  │  └─ migrations/*.sql
│  └─ mifutbol-gpui/          # Binario de escritorio
│     ├─ src/main.rs          # application() → init → ventana de login → ventana principal
│     ├─ src/app.rs           # Estado raíz: perfil, Db, navegación, ajustes (Global)
│     ├─ src/sidebar.rs       # Módulos visibles según el modo
│     ├─ src/screens/<modulo>/{lista.rs, ficha.rs, formulario.rs}
│     ├─ src/widgets/         # Componentes propios reutilizables (tarjeta de partido, selector de cancha…)
│     └─ assets/              # Íconos, imágenes, fuentes
└─ tests/                     # Caracterización y sync con fixtures
```

Regla de dependencias: `mifutbol-gpui → mifutbol-core`, nunca al revés. `mifutbol-core` no conoce GPUI (así también lo puede seguir usando la TUI de MiFutbolR si se decide compartirlo).

### 13.2 Dependencias propuestas

| Necesidad | Crate | Reemplaza en C |
|---|---|---|
| UI | `gpui-kit = "1.0"` (o `gpui` + `gpui_platform` + `gpui-component` por separado) | `menu.c`, `utils.c` (UI), `estilo.c`, `ascii_charts.c` |
| SQLite | `rusqlite = { version = "0.41", features = ["bundled", "backup"] }` | `sqlite3.c`, `db.c` |
| JSON | `serde` + `serde_json` | `cJSON.c` |
| HTTP | `ureq` 3 (bloqueante, en hilo de fondo) | `curl.exe` |
| Fechas | `jiff` (la usa MiFutbolR) | `time.h`, parseos manuales |
| Rutas del sistema | `directories` | `SHGetFolderPathA`, rutas `./data` |
| Contraseñas | `pbkdf2`, `sha2`, `zeroize` | `pbkdf2_sha256.c`, `secure_zero` |
| Aleatorio / UUID | `rand`, `uuid` (v4) | `random_utils.c`, `SQL_UUID` |
| Diálogo de archivos | `rfd` | Ingreso manual de rutas |
| Imágenes | `img()` de GPUI (+ `image` si hace falta redimensionar) | Visor externo |
| PDF / ODS / XLSX | Código de MiFutbolR (`util/`) o `printpdf`, `rust_xlsxwriter` | `pdfgen.c`, `export_ods.c` |
| Errores | `thiserror` (core), `anyhow` (app) | Códigos de retorno + `ui_error` |
| Logs | `tracing` + `tracing-appender` o el logger de MiFutbolR | `app_log_*` |

### 13.3 Modelo de ejecución en GPUI

```rust
// Esqueleto verificado contra el README de gpui-kit 1.0
use gpui_kit::*;

fn main() {
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx); // obligatorio antes de usar componentes
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| App::nueva()))
            .detach_and_log_err(cx);
    });
}
```

Patrón para cargar datos sin congelar la ventana (APIs de `docs/src/concepts/async.md` de GPUI):

```rust
fn cargar(&mut self, cx: &mut Context<Self>) {
    let db = self.db.clone(); // Arc<Mutex<Connection>>
    let tarea = cx.background_spawn(async move { partido_repo::listar(&db) });
    cx.spawn(async move |this, cx| {
        let partidos = tarea.await;
        this.update(cx, |vista, cx| {
            vista.partidos = partidos;
            cx.notify();
        })
        .ok();
    })
    .detach();
}
```

- `rusqlite::Connection` es `Send` pero no `Sync`: compartirla como `Arc<Mutex<Connection>>`. Es una app de un solo usuario; un mutex alcanza y no hace falta un pool.
- Consultas chicas (un `SELECT` por id) pueden correr en el hilo de UI; listados, estadísticas, exportaciones, backups, sync y clima van al fondo.
- Navegación: `enum Pantalla { Inicio, Partidos(…), Camisetas(…), … }` en la vista raíz; el sidebar cambia la pantalla y llama a `cx.notify()`.
- Atajos: `actions!` + `cx.bind_keys` (por ejemplo `ctrl-n` nuevo, `ctrl-f` buscar, `ctrl-z` deshacer, `escape` cerrar diálogo).

### 13.4 Mapeo de pantallas a componentes de gpui-component

| Necesidad de UI | Componente (módulo de gpui-component 1.0) |
|---|---|
| Navegación entre los 25 módulos | `sidebar` (`Sidebar`, `SidebarMenu`, `SidebarMenuItem`, `SidebarGroup`) |
| Listados (partidos, camisetas, transacciones) | `table` (`Table`, `TableDelegate`, `DataTable`, orden por columna), `list` o `v_virtual_list` (lista virtualizada) |
| Formularios de alta/edición | `form` (`Form`, `Field`) + `input` (`Input`, `NumberInput`) + `select` (`Select`) + `checkbox`, `switch`, `radio`, `slider` (escalas 1–10), `rating` |
| Fechas y horas | `time` (`DatePicker`, `Calendar`, `TimeField`) |
| Calendario del módulo 1 | `time::Calendar` |
| Confirmaciones y fichas | `dialog` (`Dialog`, `AlertDialog`), `sheet` (panel lateral) |
| Avisos | `notification` (`Notification`, `NotificationList`) |
| Estadísticas y gráficos | `chart` (`LineChart`, `BarChart`, `PieChart`, `AreaChart`, `RadarChart`) |
| Pestañas dentro de un módulo | `tab` (`TabBar`, `Tab`) |
| Ajustes | `setting` (`Settings`, `SettingPage`, `SettingGroup`, `SettingItem`) |
| Búsqueda global | `command` (paleta) o `searchable_list` |
| Tema claro/oscuro | `Theme`, `ThemeMode` |
| Barra de título / estado | `title_bar`, `status_bar` (estado del sync, clima pendiente, actualización) |

### 13.5 Estructura de pantalla sugerida (partidos)

```
┌ Sidebar ───────┬───────────────────────────────────────────────────────────┐
│ Inicio         │ Partidos      [Buscar…] [Filtros ▾] [+ Nuevo]             │
│ Partidos  ●    ├───────────────────────────────────────────────────────────┤
│ Camisetas      │ Fecha       Cancha     Res  G  A  Rend  Clima   ★         │
│ Canchas        │ 22/11 21:30 La Bombonera V  2  1   8    ☀ 21°C  ★         │
│ Botines        │ …(lista virtualizada)                                     │
│ …              ├───────────────────────────────────────────────────────────┤
│ Ajustes        │ Ficha del partido seleccionado (pestañas: Datos · Rendimiento│
│ Sync ● 3 pend. │ · Detalle · Clima · Fotos/Media)                           │
└────────────────┴───────────────────────────────────────────────────────────┘
```

---

## 14. Datos: migrar las bases existentes

| Paso | Qué hacer |
|---|---|
| 1 | Al primer inicio, detectar bases de MiFutbolC en `%LOCALAPPDATA%\MiFutbolC\data\` y ofrecer importarlas |
| 2 | Copiar la base origen con la API de backup (nunca abrirla en escritura) |
| 3 | Importar con `legacy_import_service` de MiFutbolR (convierte fechas a ISO, `monto` REAL → centavos, `precio` → `precio_centavos`, `partido_id = -1` → `NULL`, códigos de cancha a máscara) |
| 4 | Conservar `uuid`, `actualizado_en`, `sync_base` y `sync_payload` para no duplicar registros en PocketBase |
| 5 | Importar `users.db` (mismos hashes PBKDF2) y copiar `Imagenes/` |
| 6 | Correr `PRAGMA integrity_check` y `foreign_key_check`; mostrar un resumen de filas por tabla |

> ⚠ Según `MiFutbolR/docs/MIGRACION_BD.md` (06/11/2026), el import legado **no traía** varias tablas (bienestar, IA, sync, tienda, multimedia, reportes, comparaciones). MiFutbolR sumó migraciones hasta la `021` después de esa fecha: **verificar qué cubre hoy** antes de prometer paridad (decisión abierta D2).

---

## 15. Plan de migración por fases

Cada fase termina con la app usable y sus tests en verde.

| Fase | Alcance | Criterio de aceptación |
|---|---|---|
| **F0. Base** | Workspace, `mifutbol-core` compilando sin TUI, ventana GPUI con login de perfil, sidebar por modo, tema, i18n | `cargo test --workspace` verde; la app abre en Windows y Linux; login con un `users.db` existente funciona |
| **F1. Núcleo** | Canchas, Camisetas, Botines (CRUD, activar/desactivar, imagen, sorteo, predeterminado) y **Partidos** completos (crear con las 3 modalidades, listar, modificar con derivados R5, eliminar con gasto R8, favoritos, tags, búsqueda, últimos) | Reglas R1–R13 con test; un partido creado en GPUI se ve igual en MiFutbolR |
| **F2. Datos** | Importar bases de MiFutbolC, backup/restauración, integridad, deshacer, exportar CSV/JSON | Importar una base real de MiFutbolC y obtener los mismos totales (partidos, goles, asistencias, victorias) |
| **F3. Sync y clima** | Sync v2 (config, login, sync, subir todo, conflictos, auto-sync), clima diferido Open-Meteo | Fixtures del servidor pasan ida y vuelta; un partido sincroniza con MiFutbolC y MiFutbolR |
| **F4. Analítica** | Estadísticas (todas las vistas de 3.2), Records & Rankings, Logros, Calendario, gráficos | Caracterización: mismos números que MiFutbolC sobre la misma base |
| **F5. Gestión** | Lesiones, Finanzas (+ presupuestos), Equipos, Torneos, Temporadas, Recordatorios, Notificaciones | CRUD + reglas de cada módulo con test |
| **F6. Personal** | Bienestar, Carrera, Análisis (comparador, entrenador heurístico, química), Colecciones, Tiendas, Multimedia, Amigos | Paridad funcional con el inventario de 3.2 |
| **F7. Salidas y entrega** | Resumen compartible, reportes, PDF, ODS/XLSX, Markdown, búsqueda global, actualizaciones, instalador (Inno Setup como `MiFutbolR.iss`) y `.desktop` en Linux | Instalador probado en una PC limpia; CHANGELOG al día |

---

## 16. Riesgos y decisiones abiertas

### 16.1 Decisiones abiertas

| ID | Pregunta | Opciones | Recomendación |
|---|---|---|---|
| **D1** | ¿Reutilizar el núcleo de MiFutbolR o portar de cero desde MiFutbolC? | **A)** Extraer `domain/db/services/util` de MiFutbolR a `mifutbol-core` (compartido o copiado). **B)** Portar de cero con este documento | **A**: ahorra el grueso del trabajo y ya cumple el contrato v2. Costo: heredar sus decisiones y revisar su paridad |
| **D2** | ¿Qué esquema de base usa MiFutbolGPUI? | **A)** El de MiFutbolR + import legado. **B)** El de MiFutbolC tal cual (`user_version 17`), para abrir el mismo `.db` sin importar | **A**: esquema más limpio (centavos, FKs, fechas ISO). B solo si necesitás usar MiFutbolC y GPUI en paralelo sobre el mismo archivo |
| **D3** | ¿El núcleo se comparte entre MiFutbolR y MiFutbolGPUI o se copia? | Compartir (dependencia por ruta o repo común) vs copiar | Copiar al inicio; compartir solo si vas a mantener las dos apps vivas |
| **D4** | ¿Se portan los 25 módulos o se recorta alcance? | Paridad total vs priorizar (como hizo MiFutbolMobile) | Paridad, pero en el orden de las fases; F6 se puede recortar |
| **D5** | ¿Se conserva el modo Personalizado (`custom_menus`)? | Sí / reemplazar por "ocultar módulos" en Ajustes | Reemplazarlo por un interruptor por módulo en Ajustes (misma idea, más simple en GUI) |

### 16.2 Riesgos

| Riesgo | Impacto | Mitigación |
|---|---|---|
| GPUI 0.3 es joven y su API cambia entre versiones | Roturas al actualizar | Fijar versiones exactas (`=0.3.0`), actualizar a propósito y en una rama |
| Linux: GPUI dibuja con `gpui_renderer_wgpu` sobre Wayland o X11 (features por defecto) | No abre en PCs sin drivers gráficos compatibles | Probar en CI con build; documentar requisitos |
| Windows sin Direct3D 11 (PCs muy viejas o VMs) | No abre | Documentar el requisito; mensaje de error claro |
| Tamaño del binario y tiempo de compilación (GPUI es grande) | CI lento | `profile.release` con `lto = "thin"`, caché de `target` en CI |
| Paridad de estadísticas (más de 60 vistas) | Números distintos a MiFutbolC | Tests de caracterización con una base real (F4) |
| Import legado incompleto | Datos perdidos | Resumen de filas por tabla y backup previo (sección 14) |
| Datos con FKs rotas (origen con `foreign_keys` apagado) | El import falla al activar FKs | `foreign_key_check` antes, filas huérfanas a "Sin cancha/Sin camiseta" o al log |

---

## 17. Referencias

| Recurso | Ubicación |
|---|---|
| Código origen | `..\MiFutbolC\`, commit `969d094` |
| Esquema base | `db.c:890-1569`; migraciones `db.c:671-688`, `db.c:1818-1885` |
| Sync v2 (C) | `sync_entidades.c`, `sync_queue.c`, `sync_http.c`, `sync.c` |
| Contrato de sync | `MiFutbolServidor/CONTRATO_SYNC.md`, `MiFutbolServidor/fixtures/` |
| Bugs recurrentes y estándares | `..\MiFutbolC\docs\ai-memory\` |
| Manual de usuario | `..\MiFutbolC\Manual_Usuario_MiFutbolC.md` |
| Análisis previos | `..\MiFutbolC\MiFutbolMobile.md` (alcance móvil), `MiFutbolR/mifutbolr/docs/ANALISIS_MIFUTBOLC.md`, `MiFutbolR/mifutbolr/docs/MIGRACION_BD.md` |
| Port Rust existente | `MiFutbolR/mifutbolr/src/{domain,db,services,util}` |
| GPUI | <https://github.com/zed-industries/gpui> · <https://gpui.rs> · <https://zed.dev/blog/gpui-own-repository> |
| GPUI Component / Kit | <https://github.com/longbridge/gpui-kit> · <https://gpui-kit.com> |

---

## 18. Prueba de compilación del stack

Se compiló el ejemplo oficial de `gpui-kit` 1.0 (ventana con `Label` + `Button`) junto con `rusqlite 0.41 (bundled)` en esta PC (Windows 11, Rust 1.100.1), con `cargo build`.

- **Resultado: compila y abre.** `cargo build` terminó sin errores (perfil `dev`, **10 min 10 s** en frío, binario debug de ~727 MB por la información de depuración). Al ejecutarlo, el proceso abrió su ventana (handle válido), siguió vivo a los 6 s y no escribió errores en stderr.
- **Para el proyecto real:** la primera compilación tarda; conviene `[profile.dev] opt-level = 1` para dependencias (como MiFutbolR), caché de `target` en CI y `profile.release` con `lto = "thin"`, `codegen-units = 1` y `strip = true`.

Proyecto de prueba usado (`Cargo.toml`):

```toml
[package]
name = "gpui_probe"
version = "0.1.0"
edition = "2024"

[dependencies]
gpui-kit = "1.0.0"
rusqlite = { version = "0.41", features = ["bundled", "backup"] }
```

`src/main.rs`: el "Basic Example" del README de `gpui-kit` 1.0 (`HelloWorld` con `Label` y `Button`), con `gpui_kit::application().run(…)`, `gpui_kit::init(cx)` y `gpui_kit::open_window(…)`.

---

## Checklist antes de escribir la primera línea de MiFutbolGPUI

- [ ] D1 y D2 decididas (punto de partida y esquema).
- [x] La prueba de compilación del stack (sección 18) terminó bien.
- [ ] `mifutbol-core` compila y pasa sus tests sin ratatui.
- [ ] Hay una copia de una base real de MiFutbolC para la caracterización.
- [ ] El repo nuevo tiene CI con `fmt`, `clippy` y `test` en Windows y Ubuntu.
