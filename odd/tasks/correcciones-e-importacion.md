# Correcciones e importación de la base de MiFutbolC

Objetivo: cerrar lo que la auditoría del 2026-12-16 encontró pendiente y, después, importar `mifutbol_Hamer.db` de MiFutbolC al perfil «Hamer».
Rama: ninguna (la carpeta no es un repositorio git, no hay commits). Entrega: una sola tanda local.
Pruebas: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`.

## Specs

- S1. "Haz todas las Correciones Necesarias": la importación desde MiFutbolC trae todas las tablas que tienen equivalente (`equipo_torneo`, `torneo_temporada`, `temporada_fase`, `quimica_jugador_estadistica`, `tienda`, `media`, `amigo`, `equipamiento_historial`, `notificacion`, `reporte_generado`, menús visibles), convierte bien los códigos y los importes, y avisa de lo que no tiene equivalente.
- S2. Los perfiles de MiFutbolC (`users.db`) se pueden importar desde la app.
- S3. El ejecutable de Windows no abre consola, lleva icono, muestra los errores de arranque y firma sus archivos como MiFutbolGPUI.
- S4. Hay instalador de Windows y entrada de escritorio de Linux; el aviso de versiones nuevas apunta a este proyecto.
- S5. Funciones que faltaban: elegir equipos del torneo; filtrar partidos por fechas, goles y asistencias; crear y borrar notificaciones; resumen anual y resumen narrativo de Carrera; en Ajustes, restablecer, color de acento, copias automáticas y reparar la base; reportes automáticos configurables; inicio de sesión en el idioma elegido.
- S6. Las muestras de sincronización de MiFutbolServidor se prueban dentro del proyecto.
- S7. "Luego Importa toda la DB de mifutbol_Hamer.db": con copia previa del destino, origen intacto y comparación tabla por tabla.

## Tasks

- [x] T1 (S1) Importador de MiFutbolC. Ruta: inline. Prueba: `legacy_import` y la importación real.
- [x] T2 (S2) Importar perfiles. Ruta: inline. Prueba: `perfiles_import`.
- [x] T3 (S3, S4) Ejecutable, icono, nombre, instalador y aviso de versiones. Ruta: inline. Ver L8.
- [x] T4 (S5) Funciones que faltaban. Ruta: inline. Prueba: `modulos::pruebas`.
- [x] T5 (S6) Pruebas de sincronización con las muestras del servidor. Ruta: inline. Prueba: `tests/sync_fixtures.rs`.
- [x] T6 (S1–S6) README, formato, clippy y pruebas. Ruta: inline. Ver L5 y L8.
- [x] T7 (S7) Importar la base real. Ruta: inline. Ver L6.

## Log

- L1 (2026-12-16) Pedido original: "Haz todas las Correciones Necesarias y Luego Importa toda la DB de mifutbol_Hamer.db"
- L2 «Todas las correcciones» es la lista de la auditoría previa (Engram 131).
- L3 Dos fallos que la auditoría no listó: `torneo.tipo_torneo` usa códigos opuestos en C (0 = ida y vuelta, 1 = solo ida) y aquí (0 = solo ida, 1 = ida y vuelta); `presupuesto_mensual` guarda pesos en C y centavos aquí, y sus importes llegaban como 0.
- L4 (2026-12-16) Las pruebas nuevas se escribieron junto con el código, no antes: no hay RED observado por separado. La prueba de la copia previa sí encontró un fallo real: el importador se rompía si `quimica_jugador_estadistica` no tenía `partido_id`.
- L5 (2026-12-16) `cargo fmt --check` y clippy `-D warnings` sin avisos; 282 pruebas pasan y una de red queda ignorada.
- L6 (2026-12-16) Importación real: 188 filas. Copia previa en `backups/Hamer/backup_20261216_120415_474_previa.db`. Comparada por id y columna contra el origen: finanzas (246 050) y precios de partidos (240 550) iguales; el origen conserva su SHA-256. Fuera: `comparacion_historial` (3 filas) y tres fotos de camisetas que no están en el disco.
- L7 (2026-12-16) Pedido: "Continua con el instalador y prueba la aplicación y que me recomiendas desde el aspecto visual para crear el Icono"
- L8 (2026-12-16) `dist/MiFutbolGPUI-Setup-0.1.0.exe` (11,8 MB): instalado en una carpeta temporal, abierto y desinstalado sin tocar los datos. Aplicación final probada con una copia de los datos: idioma e importación de perfiles en el inicio de sesión, segunda instancia, Partidos, Notificaciones, Carrera, resumen anual, Ajustes y Reportes. Dos arreglos: el inicio de sesión se desplaza si no cabe y «Último partido» no muestra «vs» sin rival. Tras ellos, clippy sin avisos y 25 pruebas de la interfaz en verde.
- L9 (2026-12-16) Icono: propuesto un balón blanco sobre cuadrado verde redondeado. Pendiente de aprobación; hoy Windows usa el de MiFutbolC y Linux el de MiFutbolR.
- L10 (2026-12-16) Pedido: "Sí, usa el boceto como icono y regenera el instalador y ademas" con cinco rasgos: balón geométrico, segmentos como circuitos, naranja cobrizo, fondo azul noche y estética minimalista legible a 32 × 32. El icono se dibuja con `crates/mifutbol-gpui/assets/icono.py` (nueve tamaños, de 256 a 16) y reemplaza a los de MiFutbolC y MiFutbolR. Ejecutable e instalador regenerados; icono comprobado en el instalador, el ejecutable, el acceso directo y la ventana.
- Sin probar: PocketBase real, Linux y un equipo limpio.
