//! Datos del perfil: copias de seguridad, exportar, importar, mantenimiento,
//! deshacer y módulos visibles.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use mifutbol_core::config::sanitize_filename;
use mifutbol_core::db::settings_repo;
use mifutbol_core::domain::{Module, dates};
use mifutbol_core::services::backup_service::{self, BackupInfo};
use mifutbol_core::services::importacion_service::{self, Formato};
use mifutbol_core::services::{
    actualizacion_service, informe_service, legacy_import_service, mobile_service, undo_service,
};

use super::{
    Accion, Alcance, Campo, Celda, Consulta, Contenido, Ctx, Efecto, EnTexto, Modulo, Res, Valores,
    accion, campo, col, dato, efecto, exige, fila, hecho, hecho_con, no_disponible, opciones,
    selector, solo_bloques, texto, titulo,
};

pub struct Datos;

const COPIAR: Accion = accion("copiar", "Crear copia");
const RESTAURAR: Accion = accion("restaurar", "Restaurar")
    .fila()
    .confirmar("¿Reemplazar los datos actuales por los de la copia? Antes se guarda una copia del estado actual.");
const BORRAR_COPIA: Accion = accion("borrar_copia", "Eliminar copia")
    .fila()
    .confirmar("¿Eliminar la copia de seguridad seleccionada? No se puede deshacer.");
const RESTAURAR_ARCHIVO: Accion = accion("restaurar_archivo", "Restaurar desde archivo")
    .archivo()
    .confirmar("¿Reemplazar los datos actuales por los de la copia? Antes se guarda una copia del estado actual.");
const IMPORTAR: Accion = accion("importar", "Importar archivos detectados")
    .confirmar("¿Importar los archivos detectados? Antes se guarda una copia del estado actual.");
const MIFUTBOLC: Accion = accion("mifutbolc", "Importar base de MiFutbolC").archivo();
const MOVIL: Accion = accion("movil", "Importar partidos del móvil").archivo();
const COMPACTAR: Accion = accion("compactar", "Compactar y optimizar")
    .confirmar("¿Compactar la base de datos? Antes se guarda una copia del estado actual.");
const REPARAR: Accion = accion("reparar", "Reparar la base")
    .confirmar("¿Reconstruir los índices de la base? Antes se guarda una copia del estado actual.");
const RESTABLECER: Accion = accion("restablecer", "Restablecer preferencias").confirmar(
    "¿Volver al tema, el modo de menú, las copias y los reportes de fábrica? Tus datos no cambian.",
);
const COPIAS_AUTO: Accion = accion("copias_auto", "Copias automáticas").form();
const VERSION: Accion = accion("version", "Buscar una versión nueva").red();
const AVISO_VERSION: Accion = accion("aviso_version", "Avisar de versiones nuevas");
const DESHACER: Accion = accion("deshacer", "Deshacer la última operación")
    .confirmar("¿Deshacer la última operación de la lista?");

const FORMATOS: [(Formato, &str); 4] = [
    (Formato::Json, "JSON"),
    (Formato::Csv, "CSV"),
    (Formato::Txt, "TXT"),
    (Formato::Html, "HTML"),
];

/// Carpeta de copias de un perfil. Es propia porque la copia de inicio borra
/// las más viejas con su mismo nombre.
pub(super) fn carpeta_copias(cx: &Ctx) -> PathBuf {
    cx.paths
        .data_dir
        .join("backups")
        .join(sanitize_filename(cx.perfil))
}

fn copiar(cx: &Ctx, etiqueta: &str) -> Res<PathBuf> {
    let carpeta = carpeta_copias(cx);
    std::fs::create_dir_all(&carpeta).txt()?;
    let ruta = carpeta.join(format!(
        "backup_{}_{etiqueta}.db",
        dates::ahora_fmt("%Y%m%d_%H%M%S_%3f")
    ));
    cx.db.backup(&ruta).txt()?;
    Ok(ruta)
}

/// Copia obligatoria antes de reemplazar o mezclar datos (R18).
fn copia_previa(cx: &Ctx) -> Res<()> {
    copiar(cx, "previa")
        .map(drop)
        .map_err(|error| format!("No se pudo guardar la copia previa: {error}"))
}

fn restaurar(cx: &mut Ctx, ruta: &Path) -> Res<Efecto> {
    backup_service::validar(ruta)?;
    copia_previa(cx)?;
    cx.db.restore_from(ruta).txt()?;
    Ok(efecto("Datos restaurados").alcance(Alcance::Ajustes))
}

/// Id de una copia derivado del nombre: no cambia aunque la lista se mueva
/// entre elegir la fila y confirmar la acción.
fn id_de(nombre: &str) -> i64 {
    let mut hash = DefaultHasher::new();
    nombre.hash(&mut hash);
    i64::from_ne_bytes(hash.finish().to_ne_bytes())
}

fn copia(cx: &Ctx, id: i64) -> Res<BackupInfo> {
    backup_service::listar(&carpeta_copias(cx), None)
        .into_iter()
        .find(|b| id_de(&b.nombre) == id)
        .ok_or_else(|| "La copia ya no existe".to_string())
}

fn formato(q: &Consulta) -> Formato {
    FORMATOS
        .into_iter()
        .find(|(_, nombre)| *nombre == q.filtro("formato"))
        .map_or(Formato::Json, |(formato, _)| formato)
}

impl Modulo for Datos {
    fn pestanas(&self) -> &'static [&'static str] {
        &[
            "Copias de seguridad",
            "Exportar",
            "Importar",
            "Mantenimiento",
            "Deshacer",
            "Módulos visibles",
        ]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        match q.pestana {
            0 => copias(cx),
            1 => Ok(Contenido {
                acciones: vec![
                    accion("ods", "Planilla ODS"),
                    accion("xlsx", "Planilla XLSX"),
                    accion("pdf", "Informe PDF"),
                    accion("todo", "Todo en JSON y Markdown"),
                    accion("para_movil", "Para el móvil"),
                    accion("carpeta_exportar", "Abrir carpeta"),
                ],
                ..solo_bloques(vec![
                    dato("Carpeta", cx.paths.export_dir.display()),
                    texto("Cada listado de la aplicación también se exporta desde su pantalla."),
                ])
            }),
            2 => Ok(importar(cx, q)),
            3 => Ok(Contenido {
                acciones: vec![
                    accion("integridad", "Verificar integridad"),
                    REPARAR,
                    COMPACTAR,
                    RESTABLECER,
                    VERSION,
                    AVISO_VERSION,
                ],
                ..solo_bloques(vec![
                    dato(
                        "Archivo de datos",
                        cx.db
                            .path()
                            .map_or_else(|| "—".to_string(), |ruta| ruta.display().to_string()),
                    ),
                    dato("Versión del esquema", cx.db.version().txt()?),
                    dato(
                        "Versión de la aplicación",
                        actualizacion_service::VERSION_ACTUAL,
                    ),
                    dato(
                        "Aviso de versiones nuevas",
                        if cx.db.settings().txt()?.buscar_actualizaciones {
                            "Sí"
                        } else {
                            "No"
                        },
                    ),
                ])
            }),
            4 => {
                let filas = undo_service::listar(cx.db.conn(), 50)
                    .txt()?
                    .into_iter()
                    .map(|u| fila![u.id; u.ts, u.operacion, u.descripcion])
                    .collect::<Vec<_>>();
                Ok(Contenido {
                    acciones: if filas.is_empty() {
                        Vec::new()
                    } else {
                        vec![DESHACER]
                    },
                    columnas: vec![
                        col("Fecha", 170.),
                        col("Operación", 120.).tr(),
                        col("Descripción", 560.),
                    ],
                    filas,
                    ..Contenido::default()
                })
            }
            _ => Ok(visibles(cx)),
        }
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
    ) -> Res<Vec<Campo>> {
        if accion != "copias_auto" {
            return no_disponible();
        }
        let dias = cx.db.settings().txt()?.copias_dias;
        let mut lista = vec![(0, "No guardar".to_string())];
        lista.extend([3, 7, 15, 30].map(|n| (n, format!("{n} días"))));
        Ok(vec![
            campo("dias", "Días que se conservan", dias)
                .opcion(opciones(lista))
                .ayuda("Se guarda una copia por día, al entrar al perfil."),
        ])
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        let exportaciones = &cx.paths.export_dir;
        let usuario = Some(cx.perfil);
        match accion {
            "copiar" => hecho_con("Copia creada", "Archivo", copiar(cx, "manual")?.display()),
            "restaurar" => {
                let ruta = copia(cx, exige(id)?)?.ruta;
                restaurar(cx, &ruta)
            }
            "restaurar_archivo" => restaurar(cx, Path::new(v.txt("archivo"))),
            "borrar_copia" => {
                backup_service::eliminar(&copia(cx, exige(id)?)?.ruta).txt()?;
                hecho("Copia eliminada")
            }
            "ods" => exportado(informe_service::exportar_ods(cx.db.conn(), exportaciones).txt()?),
            "xlsx" => exportado(informe_service::exportar_xlsx(cx.db.conn(), exportaciones).txt()?),
            "pdf" => exportado(
                informe_service::exportar_pdf(cx.db.conn(), usuario, exportaciones).txt()?,
            ),
            "para_movil" => {
                exportado(mobile_service::exportar(cx.db.conn(), usuario, exportaciones).txt()?)
            }
            "todo" => {
                let (json, markdown) =
                    informe_service::exportar_todo(cx.db.conn(), exportaciones).txt()?;
                Ok(efecto("Exportación lista").bloques(vec![
                    dato("Archivo", json.display()),
                    dato("Archivo", markdown.display()),
                ]))
            }
            "carpeta_exportar" => Ok(Efecto::default().abrir(exportaciones.clone())),
            "carpeta_importar" => Ok(Efecto::default().abrir(cx.paths.import_dir.clone())),
            "importar" => importar_archivos(cx, formato(q)),
            "mifutbolc" => importar_mifutbolc(cx, Path::new(v.txt("archivo"))),
            "movil" => {
                copia_previa(cx)?;
                let ruta = Path::new(v.txt("archivo"));
                let (nuevos, total) =
                    mobile_service::importar_partidos(cx.db.conn_mut(), ruta).txt()?;
                Ok(efecto("Importación terminada").bloques(vec![
                    dato("Partidos nuevos", nuevos),
                    dato("Partidos leídos", total),
                ]))
            }
            "movil_auto" => {
                let activo = mobile_service::alternar_auto(&cx.paths.import_dir).txt()?;
                hecho(if activo {
                    "Importación automática activada"
                } else {
                    "Importación automática desactivada"
                })
            }
            "integridad" => {
                let informe = cx.db.integrity().txt()?;
                Ok(efecto("Verificación terminada").bloques(informe.lines().map(texto).collect()))
            }
            "reparar" => {
                copia_previa(cx)?;
                let informe = cx.db.reparar().txt()?;
                Ok(efecto("Reparación terminada").bloques(informe.lines().map(texto).collect()))
            }
            "restablecer" => {
                settings_repo::restablecer(cx.db.conn()).txt()?;
                Ok(efecto("Preferencias restablecidas").alcance(Alcance::Ajustes))
            }
            "copias_auto" => {
                let mut ajustes = cx.db.settings().txt()?;
                ajustes.copias_dias = v.int("dias")?;
                cx.db.save_settings(&ajustes).txt()?;
                hecho("Copias automáticas guardadas")
            }
            "aviso_version" => {
                let mut ajustes = cx.db.settings().txt()?;
                ajustes.buscar_actualizaciones = !ajustes.buscar_actualizaciones;
                cx.db.save_settings(&ajustes).txt()?;
                hecho(if ajustes.buscar_actualizaciones {
                    "Aviso de versiones nuevas activado"
                } else {
                    "Aviso de versiones nuevas desactivado"
                })
            }
            "version" => {
                use actualizacion_service as versiones;
                let release = versiones::consultar(versiones::URL_ULTIMA_RELEASE)?;
                let (hay_nueva, mensaje) = versiones::mensaje(versiones::VERSION_ACTUAL, &release);
                Ok(Efecto {
                    url: hay_nueva.then_some(release.url),
                    ..efecto("Versiones").bloques(mensaje.lines().map(texto).collect())
                })
            }
            "compactar" => {
                copia_previa(cx)?;
                let informe = cx.db.mantenimiento().txt()?;
                Ok(efecto("Mantenimiento terminado").bloques(informe.lines().map(texto).collect()))
            }
            "deshacer" => match undo_service::deshacer_ultima(cx.db.conn()).txt()? {
                Some(descripcion) => hecho_con("Operación deshecha", "Operación", descripcion),
                None => Err("No hay operaciones para deshacer".into()),
            },
            "alternar" => {
                let indice = usize::try_from(exige(id)?).txt()?;
                let modulo = *Module::ALL
                    .get(indice)
                    .ok_or_else(|| "El módulo no existe".to_string())?;
                let oculto = settings_repo::menus_ocultos(cx.db.conn())
                    .iter()
                    .any(|clave| clave == modulo.key());
                settings_repo::set_menu_visible(cx.db.conn(), modulo.key(), oculto).txt()?;
                Ok(efecto("Menú actualizado").alcance(Alcance::Ajustes))
            }
            _ => no_disponible(),
        }
    }
}

fn exportado(ruta: PathBuf) -> Res<Efecto> {
    hecho_con("Exportación lista", "Archivo", ruta.display())
}

#[allow(clippy::cast_precision_loss)]
fn copias(cx: &Ctx) -> Res<Contenido> {
    let dias = cx.db.settings().txt()?.copias_dias;
    Ok(Contenido {
        bloques: vec![dato(
            "Copias automáticas",
            if dias > 0 {
                format!("{dias} días")
            } else {
                "No".to_string()
            },
        )],
        columnas: vec![
            col("Archivo", 360.),
            col("Fecha", 160.),
            col("Tamaño", 110.).num(),
            col("Partidos", 100.).num(),
        ],
        filas: backup_service::listar(&carpeta_copias(cx), None)
            .into_iter()
            .map(|b| {
                let tamano = Celda::con_orden(backup_service::tamano(b.bytes), b.bytes as f64);
                let partidos = b.partidos.map_or_else(|| Celda::from("—"), Celda::from);
                fila![id_de(&b.nombre); b.nombre, b.fecha, tamano, partidos]
            })
            .collect(),
        acciones: vec![
            COPIAR,
            COPIAS_AUTO,
            RESTAURAR_ARCHIVO,
            RESTAURAR,
            BORRAR_COPIA,
        ],
        ..Contenido::default()
    })
}

fn importar(cx: &Ctx, q: &Consulta) -> Contenido {
    let auto = mobile_service::auto_activo(&cx.paths.import_dir);
    let detectados = importacion_service::pendientes(&cx.paths.import_dir, formato(q));
    let mut bloques = vec![
        dato("Carpeta", cx.paths.import_dir.display()),
        dato(
            "Importación automática del móvil",
            if auto { "Sí" } else { "No" },
        ),
        texto("Guarda aquí camisetas, partidos o lesiones en el formato elegido para importarlos."),
        texto("La base de MiFutbolC solo se lee, y se importa a un perfil sin datos."),
        titulo("Archivos detectados"),
    ];
    if detectados.is_empty() {
        bloques.push(texto("Ninguno"));
    }
    bloques.extend(
        detectados
            .iter()
            .map(|(_, ruta)| texto(ruta.display().to_string())),
    );
    let mut acciones = vec![
        MIFUTBOLC,
        MOVIL,
        accion("movil_auto", "Importación automática del móvil"),
        accion("carpeta_importar", "Abrir carpeta"),
    ];
    if !detectados.is_empty() {
        acciones.insert(0, IMPORTAR);
    }
    Contenido {
        filtros: vec![selector(
            q,
            "formato",
            "Formato",
            opciones(FORMATOS.map(|(_, nombre)| (nombre, nombre))),
        )],
        acciones,
        ..solo_bloques(bloques)
    }
}

fn importar_archivos(cx: &mut Ctx, formato: Formato) -> Res<Efecto> {
    copia_previa(cx)?;
    let resumenes = importacion_service::importar(cx.db.conn_mut(), &cx.paths.import_dir, formato)?;
    let mut bloques = Vec::new();
    for r in resumenes {
        bloques.push(titulo(r.archivo.display().to_string()));
        bloques.push(dato("Importados", r.importados));
        bloques.push(dato("Omitidos", r.omitidos));
        bloques.push(dato("Errores", r.errores.len()));
        // Un archivo ilegible puede traer miles de errores iguales.
        bloques.extend(r.errores.into_iter().take(20).map(texto));
    }
    Ok(efecto("Importación terminada").bloques(bloques))
}

fn importar_mifutbolc(cx: &mut Ctx, ruta: &Path) -> Res<Efecto> {
    copia_previa(cx)?;
    let resumen = legacy_import_service::importar(cx.db.conn_mut(), ruta).txt()?;
    let mut bloques = vec![dato("Filas importadas", resumen.total())];
    // Los datos ya entraron: si fallan las imágenes se avisa sin perder el resto.
    match legacy_import_service::copiar_imagenes(ruta, &cx.paths.images_dir) {
        Ok(copiadas) => bloques.push(dato("Imágenes copiadas", copiadas)),
        Err(error) => bloques.push(texto(error.to_string())),
    }
    bloques.extend(
        resumen
            .tablas
            .into_iter()
            .filter(|(_, filas)| *filas > 0)
            .map(|(tabla, filas)| texto(format!("{tabla}: {filas}"))),
    );
    bloques.extend(resumen.advertencias.into_iter().map(texto));
    let ausentes =
        legacy_import_service::imagenes_ausentes(cx.db.conn(), &cx.paths.images_dir).txt()?;
    bloques.extend(
        ausentes
            .iter()
            .map(|ruta| dato("Imagen no encontrada", ruta)),
    );
    Ok(efecto("Importación terminada")
        .bloques(bloques)
        .alcance(Alcance::Ajustes))
}

fn visibles(cx: &Ctx) -> Contenido {
    let ocultos = settings_repo::menus_ocultos(cx.db.conn());
    Contenido {
        columnas: vec![col("Visible", 80.), col("Módulo", 320.).tr()],
        filas: Module::ALL
            .iter()
            .zip(0..)
            // Ajustes y Sincronización están siempre en el menú.
            .filter(|(m, _)| !matches!(m, Module::Ajustes | Module::Sincronizacion))
            .map(|(m, n)| fila![n; !ocultos.iter().any(|clave| clave == m.key()), m.label()])
            .collect(),
        bloques: vec![texto(
            "La selección se aplica con el modo de menú Personalizado.",
        )],
        acciones: vec![accion("alternar", "Mostrar u ocultar").fila()],
        ..Contenido::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{Datos, carpeta_copias};
    use crate::modulos::{Consulta, Ctx, Modulo, Valores};
    use mifutbol_core::config::AppPaths;
    use mifutbol_core::db::Database;
    use mifutbol_core::services::backup_service;

    fn canchas(cx: &Ctx) -> usize {
        mifutbol_core::services::cancha_service::listar(cx.db.conn(), &Default::default())
            .unwrap()
            .len()
    }

    #[test]
    fn restaurar_recupera_los_datos_y_guarda_el_estado_previo() {
        let raiz = std::env::temp_dir().join(format!("mifutbol-copias-{}", std::process::id()));
        let paths = AppPaths::with_root(&raiz);
        let mut db = Database::open_in_memory().unwrap();
        let mut cx = Ctx {
            db: &mut db,
            paths: &paths,
            perfil: "Ana",
            cuentas: None,
        };
        let cancha = |cx: &Ctx, nombre: &str| {
            cx.db
                .conn()
                .execute("INSERT INTO cancha (nombre) VALUES (?1)", [nombre])
                .unwrap()
        };
        let (q, v) = (Consulta::default(), Valores::default());
        cancha(&cx, "Uno");
        Datos.ejecutar(&mut cx, &q, "copiar", None, &v).unwrap();
        let id = Datos.cargar(&mut cx, &q).unwrap().filas[0].id;
        cancha(&cx, "Dos");
        assert_eq!(canchas(&cx), 2);

        Datos
            .ejecutar(&mut cx, &q, "restaurar", Some(id), &v)
            .unwrap();
        assert_eq!(canchas(&cx), 1);
        // La copia previa conserva las dos canchas.
        let copias = backup_service::listar(&carpeta_copias(&cx), None);
        assert_eq!(copias.len(), 2);
        assert!(copias.iter().any(|b| b.nombre.ends_with("_previa.db")));

        // Un archivo ajeno se rechaza sin tocar nada.
        let ajeno = raiz.join("texto.db");
        std::fs::write(&ajeno, b"no es una base").unwrap();
        let v = Valores(vec![("archivo", ajeno.display().to_string())]);
        assert!(
            Datos
                .ejecutar(&mut cx, &q, "restaurar_archivo", None, &v)
                .is_err()
        );
        assert_eq!(canchas(&cx), 1);
        std::fs::remove_dir_all(&raiz).ok();
    }

    /// Reemplazar o mezclar datos guarda antes una copia, aunque el perfil solo
    /// tenga datos de módulos menores.
    #[test]
    fn toda_restauracion_o_importacion_guarda_una_copia_previa() {
        let raiz = std::env::temp_dir().join(format!("mifutbol-previas-{}", std::process::id()));
        std::fs::create_dir_all(&raiz).unwrap();
        let vacia = raiz.join("vacia.db");
        Database::open_in_memory().unwrap().backup(&vacia).unwrap();
        let v = Valores(vec![("archivo", vacia.display().to_string())]);
        for (perfil, accion) in [("Ana", "restaurar_archivo"), ("Beto", "mifutbolc")] {
            let paths = AppPaths::with_root(&raiz);
            let mut db = Database::open_in_memory().unwrap();
            db.conn()
                .execute("INSERT INTO amigo (nombre) VALUES ('Leo')", [])
                .unwrap();
            let mut cx = Ctx {
                db: &mut db,
                paths: &paths,
                perfil,
                cuentas: None,
            };
            Datos
                .ejecutar(&mut cx, &Consulta::default(), accion, None, &v)
                .unwrap();
            let copias = backup_service::listar(&carpeta_copias(&cx), None);
            assert_eq!(copias.len(), 1, "{accion} no guardó la copia previa");
            let previa = Database::open(&copias[0].ruta).unwrap();
            let amigos: i64 = previa
                .conn()
                .query_row("SELECT COUNT(*) FROM amigo", [], |row| row.get(0))
                .unwrap();
            assert_eq!(amigos, 1, "{accion}");
        }
        std::fs::remove_dir_all(&raiz).ok();
    }

    /// Las tareas de inicio y la red escriben con otra conexión: restaurar
    /// mientras tanto no falla, no se cuelga ni mezcla datos a medias.
    #[test]
    fn restaurar_convive_con_el_trabajo_de_fondo() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        use crate::modulos::{EnTexto, tareas_de_inicio};

        let raiz = std::env::temp_dir().join(format!("mifutbol-fondo-{}", std::process::id()));
        std::fs::create_dir_all(&raiz).unwrap();
        let copia = raiz.join("copia.db");
        let origen = Database::open_in_memory().unwrap();
        origen
            .conn()
            .execute("INSERT INTO cancha (nombre) VALUES ('Guardada')", [])
            .unwrap();
        origen.backup(&copia).unwrap();

        let db_path = raiz.join("perfil.db");
        let sesion = crate::sesion::Sesion {
            db: Arc::new(Mutex::new(Database::open(&db_path).unwrap())),
            db_path,
            paths: Arc::new(AppPaths::with_root(&raiz)),
            perfil: "Ana".into(),
            cuentas: None,
        };
        let seguir = AtomicBool::new(true);
        let v = Valores(vec![("archivo", copia.display().to_string())]);
        std::thread::scope(|hilos| {
            let fondo = hilos.spawn(|| {
                let mut vueltas = 0;
                while seguir.load(Ordering::Relaxed) {
                    sesion
                        .aparte(|cx| {
                            tareas_de_inicio(cx);
                            cx.db
                                .conn()
                                .execute("INSERT INTO amigo (nombre) VALUES ('Leo')", [])
                                .txt()
                        })
                        .unwrap();
                    vueltas += 1;
                }
                vueltas
            });
            for _ in 0..15 {
                let resultado = sesion.con(|cx| {
                    cx.db
                        .conn()
                        .execute("INSERT INTO cancha (nombre) VALUES ('Descartada')", [])
                        .txt()?;
                    Datos.ejecutar(cx, &Consulta::default(), "restaurar_archivo", None, &v)?;
                    assert_eq!(canchas(cx), 1);
                    cx.db.integrity().txt()
                });
                let integridad = resultado.unwrap();
                assert!(integridad.contains("Integridad: ok"), "{integridad}");
            }
            seguir.store(false, Ordering::Relaxed);
            assert!(fondo.join().unwrap() > 0);
        });
        drop(sesion);
        std::fs::remove_dir_all(&raiz).ok();
    }
}
