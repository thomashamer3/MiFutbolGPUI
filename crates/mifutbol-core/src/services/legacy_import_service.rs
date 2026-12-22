//! Importación de una base legacy de MiFutbolC (§24.2).
//!
//! Estrategia: se adjunta la base legacy como `legacy`, se copian las tablas
//! presentes en ambas por intersección de columnas, se normalizan fechas y se
//! convierten los importes legacy (`monto`, `precio`) a centavos.
//! La importación exige una base destino vacía para no duplicar datos.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

/// Error de importación.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// Archivo inexistente.
    #[error("No existe el archivo: {0}")]
    NoExiste(String),
    /// Archivo sin tablas reconocibles.
    #[error("El archivo no parece una base de MiFutbolC (faltan tablas camiseta/partido).")]
    EsquemaInvalido,
    /// La base destino ya tiene datos.
    #[error("La base actual ya tiene datos; importe sobre una base vacía.")]
    DestinoConDatos,
    /// Error de SQLite.
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Error de E/S.
    #[error("E/S: {0}")]
    Io(String),
}

/// Resultado de la importación.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportResumen {
    /// Filas copiadas por tabla.
    pub tablas: Vec<(String, usize)>,
    /// Advertencias (por ejemplo, claves foráneas inválidas).
    pub advertencias: Vec<String>,
}

impl ImportResumen {
    /// Total de filas importadas.
    #[must_use]
    pub fn total(&self) -> usize {
        self.tablas.iter().map(|(_, filas)| filas).sum()
    }
}

/// Tablas que se importan, en un orden seguro con FKs desactivadas.
const TABLAS: &[&str] = &[
    "camiseta",
    "botin",
    "cancha",
    "cancha_tipo",
    "cancha_superficie",
    "partido",
    "partido_meta",
    "partido_tag",
    "equipo",
    "jugador",
    "lesion",
    "financiamiento",
    "presupuesto_mensual",
    "carrera_identidad",
    "carrera_partido_hito",
    "carrera_resumen_narrativo",
    "entrenamiento_plan",
    "progresion_jugador",
    "torneo",
    "partido_torneo",
    "equipo_historial",
    "equipo_torneo",
    "temporada",
    "temporada_fase",
    "torneo_temporada",
    "tienda",
    "media",
    "amigo",
    "equipamiento_historial",
    "notificacion",
    "reporte_generado",
    "partido_clima_pendiente",
    // Módulos portados de MiFutbolC (mismas tablas y columnas); después de
    // camiseta y partido por sus claves foráneas.
    "bienestar_habito",
    "bienestar_entrenamiento",
    "bienestar_comida",
    "bienestar_sesion_mental",
    "bienestar_salud",
    "bienestar_recomendacion",
    "bienestar_ejercicio",
    "bienestar_entrenamiento_ejercicio",
    "bienestar_dia_nutricional",
    "bienestar_objetivo",
    "bienestar_plan_entrenamiento",
    "bienestar_control_medico",
    "bienestar_estudio_archivo",
    "bienestar_menu_imagen",
    "coleccion",
    "inventario_item",
    "coleccion_inventario",
    "consejos_historial",
    "ia_config",
];

/// Tablas con filas sembradas por las migraciones: se vacían antes de copiar
/// para que los datos legacy las reemplacen en vez de chocar (UNIQUE / id = 1).
const SEMBRADAS: &[&str] = &[
    "carrera_identidad",
    "bienestar_salud",
    "coleccion",
    "ia_config",
];

/// Tablas de MiFutbolC que no entran en el aviso de «sin equivalente»: las trata
/// otra función, o son datos que aquí se calculan o ajustes de su consola.
const APARTE: &[&str] = &[
    "settings",
    "custom_menus",
    "quimica_jugador_estadistica",
    "reporte_config",
    "usuario",
    "estadistica",
    "jugador_estadisticas",
    "equipo_torneo_estadisticas",
    "mensual_resumen",
    "temporada_resumen",
    "perfil_usuario_ia",
    "partido_id_secuencia",
    "partido_listado_config",
    "atajo_config",
    "backup_config",
    "sync_config",
    "sync_dirty",
    "sync_conflicto",
    "sync_tombstones",
];

/// Importa una base legacy sobre una conexión destino vacía.
pub fn importar(conn: &mut Connection, ruta: &Path) -> Result<ImportResumen, ImportError> {
    if !ruta.is_file() {
        return Err(ImportError::NoExiste(ruta.display().to_string()));
    }

    let destino_vacio: i64 = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM camiseta) + (SELECT COUNT(*) FROM partido)
              + (SELECT COUNT(*) FROM cancha) + (SELECT COUNT(*) FROM botin)",
        [],
        |row| row.get(0),
    )?;
    if destino_vacio > 0 {
        return Err(ImportError::DestinoConDatos);
    }

    // Solo lectura: la base de MiFutbolC nunca se modifica al importar.
    conn.execute(
        "ATTACH DATABASE ?1 AS legacy",
        params![uri_solo_lectura(ruta)],
    )?;

    let resultado = importar_adjunta(conn);
    let _ = conn.execute_batch("DETACH DATABASE legacy");
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;

    let mut resumen = resultado?;
    let fk_invalidas: i64 =
        conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if fk_invalidas > 0 {
        resumen.advertencias.push(format!(
            "{fk_invalidas} claves foráneas inválidas tras importar"
        ));
    }
    Ok(resumen)
}

/// Copia a `destino` (el `Imagenes/` de esta aplicación) los archivos de las
/// carpetas `Imagenes/` e `images/` de MiFutbolC, buscadas junto a la base legacy,
/// en la carpeta de arriba y en `Documentos/MiFutbolC`. El origen solo se lee; un archivo que ya existe con el
/// mismo nombre se saltea (las rutas guardadas son `Imagenes/<nombre>`).
/// Devuelve cuántos archivos se copiaron.
pub fn copiar_imagenes(ruta_db: &Path, destino: &Path) -> Result<usize, ImportError> {
    let io = |error: std::io::Error| ImportError::Io(error.to_string());
    let base = ruta_db.parent().unwrap_or(Path::new(""));
    let documentos = destino.ancestors().nth(2).map(|d| d.join("MiFutbolC"));
    let mut copiados = 0;
    for dir in [Some(base), base.parent(), documentos.as_deref()]
        .into_iter()
        .flatten()
    {
        for carpeta in ["Imagenes", "images"] {
            let Ok(entradas) = std::fs::read_dir(dir.join(carpeta)) else {
                continue;
            };
            for entrada in entradas.flatten() {
                let origen = entrada.path();
                let objetivo = destino.join(entrada.file_name());
                if !origen.is_file() || objetivo.exists() {
                    continue;
                }
                std::fs::create_dir_all(destino).map_err(io)?;
                std::fs::copy(&origen, &objetivo).map_err(io)?;
                copiados += 1;
            }
        }
    }
    Ok(copiados)
}

/// Imágenes que citan los datos y no están en la carpeta `imagenes`.
pub fn imagenes_ausentes(conn: &Connection, imagenes: &Path) -> Result<Vec<String>, ImportError> {
    let mut stmt = conn.prepare(
        "SELECT imagen_ruta FROM camiseta UNION SELECT imagen_ruta FROM botin
          UNION SELECT imagen_ruta FROM cancha UNION SELECT imagen_ruta FROM equipo",
    )?;
    let rutas = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(rutas
        .into_iter()
        .filter(|ruta| {
            Path::new(ruta)
                .file_name()
                .is_some_and(|nombre| !imagenes.join(nombre).is_file())
        })
        .collect())
}

/// URI `file:` de solo lectura (rusqlite abre las conexiones con URIs habilitadas).
fn uri_solo_lectura(ruta: &Path) -> String {
    let ruta = std::fs::canonicalize(ruta).unwrap_or_else(|_| ruta.to_path_buf());
    let texto = ruta.to_string_lossy().replace('\\', "/");
    // `canonicalize` en Windows devuelve `//?/C:/...`; SQLite espera `/C:/...`.
    let texto = texto.trim_start_matches("//?/");
    let mut uri = String::from("file:");
    if !texto.starts_with('/') {
        uri.push('/');
    }
    for caracter in texto.chars() {
        match caracter {
            '%' => uri.push_str("%25"),
            ' ' => uri.push_str("%20"),
            '?' => uri.push_str("%3f"),
            '#' => uri.push_str("%23"),
            otro => uri.push(otro),
        }
    }
    uri.push_str("?mode=ro");
    uri
}

fn importar_adjunta(conn: &mut Connection) -> Result<ImportResumen, ImportError> {
    let tablas_legacy: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT name FROM legacy.sqlite_master WHERE type = 'table' ORDER BY name")?;
        stmt.query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    if !tablas_legacy.iter().any(|tabla| tabla == "camiseta")
        || !tablas_legacy.iter().any(|tabla| tabla == "partido")
    {
        return Err(ImportError::EsquemaInvalido);
    }

    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let mut resumen = ImportResumen::default();

    let tx = conn.transaction()?;
    // Sin historial de deshacer durante la copia masiva: cada fila dispararía un
    // trigger con json_object de toda la fila (~5x más lento). Va dentro de la
    // transacción, así un error deja la bandera como estaba.
    tx.execute("UPDATE undo_control SET suspendido = 1 WHERE id = 1", [])?;
    for tabla in TABLAS {
        if !tablas_legacy.iter().any(|legacy| legacy == tabla) {
            continue;
        }
        let destino = columnas(&tx, tabla, false)?;
        let origen = columnas(&tx, tabla, true)?;
        if destino.is_empty() || origen.is_empty() {
            continue;
        }
        let (columnas_destino, columnas_origen) = mapear(tabla, &destino, &origen);
        if columnas_destino.is_empty() {
            continue;
        }
        // Las tablas singleton sembradas se reemplazan con los datos legacy.
        if SEMBRADAS.contains(tabla) {
            let filas_legacy: i64 = tx.query_row(
                &format!("SELECT COUNT(*) FROM legacy.\"{tabla}\""),
                [],
                |row| row.get(0),
            )?;
            if filas_legacy > 0 {
                tx.execute(&format!("DELETE FROM main.\"{tabla}\""), [])?;
            }
        }
        let lista_destino = columnas_destino
            .iter()
            .map(|columna| format!("\"{columna}\""))
            .collect::<Vec<_>>()
            .join(", ");
        // C admite NULL donde aquí la columna es obligatoria.
        let defectos = defectos(&tx, tabla)?;
        let lista_origen = columnas_destino
            .iter()
            .zip(columnas_origen)
            .map(|(columna, expresion)| {
                match defectos.iter().find(|(nombre, _)| nombre == columna) {
                    Some((_, defecto)) => format!("IFNULL({expresion}, ({defecto}))"),
                    None => expresion,
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        // C repite el torneo una vez por fase de la temporada; aquí va una sola vez.
        let distinto = if *tabla == "torneo_temporada" {
            "DISTINCT"
        } else {
            ""
        };
        let sql = format!(
            "INSERT INTO main.\"{tabla}\" ({lista_destino}) SELECT {distinto} {lista_origen} FROM legacy.\"{tabla}\""
        );
        tx.execute(&sql, [])?;
        let filas = tx.changes() as usize;
        resumen.tablas.push((tabla.to_string(), filas));
    }

    // Normalizaciones posteriores.
    tx.execute(
        "UPDATE partido SET fecha_hora = fecha_hora || ':00'
          WHERE length(fecha_hora) = 16 AND substr(fecha_hora, 11, 1) = ' '",
        [],
    )?;
    tx.execute("UPDATE partido SET mes_anio = substr(fecha_hora, 1, 7)", [])?;
    tx.execute(
        "UPDATE lesion
            SET fecha = substr(fecha, 7, 4) || '-' || substr(fecha, 4, 2) || '-' || substr(fecha, 1, 2)
                        || substr(fecha, 11)
          WHERE fecha LIKE '__/__/____%'",
        [],
    )?;
    tx.execute(
        "UPDATE lesion SET fecha = fecha || ':00'
          WHERE length(fecha) = 16 AND substr(fecha, 11, 1) = ' '",
        [],
    )?;

    tx.execute(
        "UPDATE torneo SET cantidad_equipos =
            (SELECT COUNT(*) FROM equipo_torneo WHERE torneo_id = torneo.id)",
        [],
    )?;

    preferencias_legacy(&tx, &tablas_legacy)?;
    poblar_canchas_hijas(&tx)?;
    convertir_quimica(&tx, &tablas_legacy, &mut resumen)?;
    avisos(&tx, &tablas_legacy, &mut resumen)?;
    tx.execute("UPDATE undo_control SET suspendido = 0 WHERE id = 1", [])?;
    tx.commit()?;
    Ok(resumen)
}

/// MiFutbolC anota la química por partido y por nombre escrito a mano; aquí es una
/// dupla de jugadores con totales. Cada dupla es el usuario con un compañero, y los
/// nombres que no están en ningún equipo entran en un equipo inactivo propio.
fn convertir_quimica(
    conn: &Connection,
    tablas_legacy: &[String],
    resumen: &mut ImportResumen,
) -> Result<(), rusqlite::Error> {
    const TABLA: &str = "quimica_jugador_estadistica";
    const EQUIPO: &str = "Compañeros de MiFutbolC";
    if !tablas_legacy.iter().any(|tabla| tabla == TABLA) {
        return Ok(());
    }
    let origen = columnas(conn, TABLA, true)?;
    if !origen.iter().any(|columna| columna == "partido_id") {
        let filas: i64 =
            conn.query_row(&format!("SELECT COUNT(*) FROM legacy.{TABLA}"), [], |row| {
                row.get(0)
            })?;
        if filas > 0 {
            resumen.advertencias.push(format!(
                "Química: {filas} registros con un formato desconocido no se copiaron"
            ));
        }
        return Ok(());
    }
    // Las bases viejas no tienen todas las columnas.
    let texto = |columna: &str| {
        if origen.iter().any(|c| c == columna) {
            format!("TRIM(IFNULL(q.\"{columna}\", ''))")
        } else {
            "''".to_string()
        }
    };
    let numero = |columna: &str| {
        if origen.iter().any(|c| c == columna) {
            format!("MAX(IFNULL(q.\"{columna}\", 0), 0)")
        } else {
            "0".to_string()
        }
    };
    let (jugador, asistido) = (texto("jugador"), texto("companero_asistido"));
    let (comentario, posicion) = (texto("comentario"), texto("posicion"));
    let rating = numero("rating");
    let sql = format!(
        "SELECT companero, COUNT(*), COUNT(DISTINCT partido_id),
                COUNT(DISTINCT CASE WHEN resultado = 1 THEN partido_id END),
                SUM(goles), SUM(asistencias), IFNULL(group_concat(NULLIF(nota, ''), ' · '), '')
           FROM (SELECT q.id AS id, q.partido_id AS partido_id, p.resultado AS resultado,
                        CASE WHEN {jugador} <> '' THEN {jugador} ELSE {asistido} END AS companero,
                        {goles} AS goles, {propias} + {al_usuario} + {del_usuario} AS asistencias,
                        LTRIM({comentario}
                          || CASE WHEN {posicion} <> '' THEN ' · Posición: ' || {posicion} ELSE '' END
                          || CASE WHEN {jugador} <> '' AND {asistido} <> '' THEN ' · Asistió a ' || {asistido} ELSE '' END
                          || CASE WHEN {rating} > 0 THEN ' · Rating ' || {rating} ELSE '' END, ' ·') AS nota
                   FROM legacy.{TABLA} q LEFT JOIN legacy.partido p ON p.id = q.partido_id
                  ORDER BY q.id)
          GROUP BY companero COLLATE NOCASE ORDER BY MIN(id)",
        goles = numero("goles"),
        propias = numero("asistencias"),
        al_usuario = numero("asistencias_al_usuario"),
        del_usuario = numero("asistencias_del_usuario"),
    );
    type Dupla = (String, i64, i64, i64, i64, i64, String);
    let duplas: Vec<Dupla> = conn
        .prepare(&sql)?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    if duplas.is_empty() {
        return Ok(());
    }

    let usuario: String = if tablas_legacy.iter().any(|tabla| tabla == "usuario") {
        conn.query_row(
            "SELECT TRIM(nombre) FROM legacy.usuario WHERE TRIM(nombre) <> '' ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?
    } else {
        None
    }
    .unwrap_or_else(|| "Usuario".to_string());

    let mut equipo: Option<i64> = None;
    let mut agregados: Vec<String> = Vec::new();
    let mut id_de = |nombre: &str| -> Result<i64, rusqlite::Error> {
        let existente = conn
            .query_row(
                "SELECT id FROM main.jugador WHERE TRIM(nombre) = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
                [nombre],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existente {
            return Ok(id);
        }
        // Un equipo admite 100 números: al llenarse se abre otro.
        let numero = agregados.len() % 100;
        if numero == 0 {
            equipo = None;
        }
        let equipo_id = match equipo {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO main.equipo (nombre, activa) VALUES (?1, 0)",
                    [EQUIPO],
                )?;
                *equipo.insert(conn.last_insert_rowid())
            }
        };
        conn.execute(
            "INSERT INTO main.jugador (equipo_id, nombre, numero, posicion) VALUES (?1, ?2, ?3, 2)",
            params![equipo_id, nombre, numero as i64],
        )?;
        agregados.push(nombre.to_string());
        Ok(conn.last_insert_rowid())
    };

    let usuario_id = id_de(&usuario)?;
    let (mut convertidas, mut omitidas) = (0, 0);
    for (companero, filas, partidos, victorias, goles, asistencias, nota) in duplas {
        let companero_id = if companero.is_empty() {
            usuario_id
        } else {
            id_de(&companero)?
        };
        // Sin compañero, o con el propio usuario, no hay dupla.
        if companero_id == usuario_id {
            omitidas += filas;
            continue;
        }
        conn.execute(
            "INSERT INTO main.quimica_jugador_estadistica
                (jugador1_id, jugador2_id, partidos, victorias, goles, asistencias, comentario)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                usuario_id,
                companero_id,
                partidos,
                victorias,
                goles,
                asistencias,
                nota
            ],
        )?;
        convertidas += filas;
    }
    resumen
        .tablas
        .push((TABLA.to_string(), convertidas as usize));
    if !agregados.is_empty() {
        resumen.advertencias.push(format!(
            "Química: estos nombres no estaban en ningún equipo y se agregaron al equipo inactivo «{EQUIPO}»: {}",
            agregados.join(", ")
        ));
    }
    if omitidas > 0 {
        resumen.advertencias.push(format!(
            "Química: {omitidas} registros sin compañero no se copiaron"
        ));
    }
    Ok(())
}

/// Anota lo que no pudo entrar igual que en el origen.
fn avisos(
    conn: &Connection,
    tablas_legacy: &[String],
    resumen: &mut ImportResumen,
) -> Result<(), rusqlite::Error> {
    let copas: Option<String> = conn.query_row(
        "SELECT group_concat(nombre, ', ') FROM main.torneo WHERE tipo_torneo NOT IN (0, 1)",
        [],
        |row| row.get(0),
    )?;
    if let Some(copas) = copas {
        resumen.advertencias.push(format!(
            "Torneos de eliminación o por grupos: aquí el fixture es de todos contra todos, solo ida: {copas}"
        ));
    }
    let mut ajenas = Vec::new();
    for tabla in tablas_legacy {
        if tabla.starts_with("sqlite_")
            || TABLAS.contains(&tabla.as_str())
            || APARTE.contains(&tabla.as_str())
        {
            continue;
        }
        let filas: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM legacy.\"{tabla}\""),
            [],
            |row| row.get(0),
        )?;
        if filas > 0 {
            ajenas.push(format!("{tabla} ({filas})"));
        }
    }
    if !ajenas.is_empty() {
        resumen.advertencias.push(format!(
            "Sin equivalente en MiFutbolGPUI, no se copiaron: {}",
            ajenas.join(", ")
        ));
    }
    Ok(())
}

fn poblar_canchas_hijas(conn: &Connection) -> Result<(), rusqlite::Error> {
    use crate::domain::cancha_codes;

    let canchas: Vec<(i64, i64, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, tipo_cancha_codigo, superficie_codigo FROM main.cancha ORDER BY id",
        )?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?
    };
    conn.execute("DELETE FROM main.cancha_tipo", [])?;
    conn.execute("DELETE FROM main.cancha_superficie", [])?;
    for (cancha_id, tipos_codigo, superficie_codigo) in canchas {
        for tipo in cancha_codes::decode_tipos(tipos_codigo) {
            conn.execute(
                "INSERT OR IGNORE INTO main.cancha_tipo (cancha_id, tipo_codigo) VALUES (?1, ?2)",
                params![cancha_id, tipo.as_i64()],
            )?;
        }
        for superficie in cancha_codes::decode_superficies(superficie_codigo) {
            conn.execute(
                "INSERT OR IGNORE INTO main.cancha_superficie (cancha_id, superficie_codigo) VALUES (?1, ?2)",
                params![cancha_id, superficie.as_i64()],
            )?;
        }
    }
    Ok(())
}

fn preferencias_legacy(conn: &Connection, tablas_legacy: &[String]) -> Result<(), rusqlite::Error> {
    let hay = |nombre: &str| tablas_legacy.iter().any(|tabla| tabla == nombre);
    if hay("custom_menus") {
        conn.execute(
            "INSERT OR REPLACE INTO main.custom_menus (menu_name, enabled)
             SELECT menu_name, IFNULL(enabled, 0) <> 0 FROM legacy.custom_menus",
            [],
        )?;
    }
    if hay("reporte_config") {
        conn.execute(
            "UPDATE main.settings SET reporte_dias = IFNULL(
                (SELECT MIN(CASE lower(periodicidad) WHEN 'diario' THEN 1 WHEN 'mensual' THEN 30 ELSE 7 END)
                   FROM legacy.reporte_config WHERE habilitado = 1), 0)
              WHERE id = 1",
            [],
        )?;
    }
    if !tablas_legacy.iter().any(|tabla| tabla == "settings") {
        return Ok(());
    }
    let destino = columnas(conn, "settings", false)?;
    let origen = columnas(conn, "settings", true)?;
    let asignaciones: Vec<String> = [
        "theme",
        "language",
        "mode",
        "text_size",
        "image_viewer",
        "botin_predeterminado",
    ]
    .iter()
    .filter(|campo| {
        destino.iter().any(|columna| columna == *campo)
            && origen.iter().any(|columna| columna == *campo)
    })
    .map(|campo| format!("\"{campo}\" = (SELECT \"{campo}\" FROM legacy.settings WHERE id = 1)"))
    // El celeste (0) y el blanco (5) de la consola quedan en el color del tema.
    .chain(origen.iter().any(|columna| columna == "acento").then(|| {
        "\"acento\" = (SELECT CASE WHEN \"acento\" BETWEEN 1 AND 4 THEN \"acento\" ELSE 0 END
                         FROM legacy.settings WHERE id = 1)"
            .to_string()
    }))
    .collect();
    if asignaciones.is_empty() {
        return Ok(());
    }
    conn.execute(
        &format!(
            "UPDATE main.settings SET {} WHERE id = 1",
            asignaciones.join(", ")
        ),
        [],
    )?;
    Ok(())
}

fn columnas(conn: &Connection, tabla: &str, legacy: bool) -> Result<Vec<String>, rusqlite::Error> {
    let sql = if legacy {
        format!("PRAGMA legacy.table_info(\"{tabla}\")")
    } else {
        format!("PRAGMA main.table_info(\"{tabla}\")")
    };
    let mut stmt = conn.prepare(&sql)?;
    let columnas = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(columnas)
}

/// Columnas obligatorias de la tabla destino con su valor por defecto.
fn defectos(conn: &Connection, tabla: &str) -> Result<Vec<(String, String)>, rusqlite::Error> {
    conn.prepare(
        "SELECT name, dflt_value FROM pragma_table_info(?1)
          WHERE \"notnull\" = 1 AND dflt_value IS NOT NULL",
    )?
    .query_map([tabla], |row| Ok((row.get(0)?, row.get(1)?)))?
    .collect()
}

/// Devuelve las columnas destino y sus expresiones de origen.
fn mapear(tabla: &str, destino: &[String], origen: &[String]) -> (Vec<String>, Vec<String>) {
    let tiene = |nombre: &str| origen.iter().any(|columna| columna == nombre);
    let mut columnas_destino = Vec::new();
    let mut expresiones = Vec::new();

    for columna in destino {
        let expresion = match (tabla, columna.as_str()) {
            ("financiamiento", "monto_centavos") => {
                if tiene("monto_centavos") {
                    Some("\"monto_centavos\"".to_string())
                } else if tiene("monto") {
                    Some("CAST(ROUND(\"monto\" * 100) AS INTEGER)".to_string())
                } else {
                    Some("0".to_string())
                }
            }
            ("partido", "precio_centavos") => {
                if tiene("precio_centavos") {
                    Some("\"precio_centavos\"".to_string())
                } else if tiene("precio") {
                    Some("CAST(ROUND(\"precio\" * 100) AS INTEGER)".to_string())
                } else {
                    Some("0".to_string())
                }
            }
            ("equipamiento_historial", "precio_centavos") => {
                Some("MAX(CAST(ROUND(IFNULL(\"precio\", 0) * 100) AS INTEGER), 0)".to_string())
            }
            ("equipamiento_historial", "rating") => {
                Some("MIN(MAX(IFNULL(\"rating\", 5), 1), 10)".to_string())
            }
            ("presupuesto_mensual", "presupuesto_total_centavos") if tiene("presupuesto_total") => {
                Some("\"presupuesto_total\" * 100".to_string())
            }
            ("presupuesto_mensual", "limite_gasto_centavos") if tiene("limite_gasto") => {
                Some("\"limite_gasto\" * 100".to_string())
            }
            // C: 0 = ida y vuelta, 1 = solo ida; aquí es al revés.
            ("torneo", "tipo_torneo") if tiene("tipo_torneo") => Some(
                "CASE \"tipo_torneo\" WHEN 0 THEN 1 WHEN 1 THEN 0 ELSE \"tipo_torneo\" END".to_string(),
            ),
            ("torneo", "equipo_fijo_id") if tiene("equipo_fijo_id") => Some(
                "CASE WHEN \"equipo_fijo_id\" > 0 THEN \"equipo_fijo_id\" END".to_string(),
            ),
            ("temporada_fase", "tipo") if tiene("tipo_fase") => Some(
                "CASE \"tipo_fase\" WHEN '0' THEN 'pretemporada' WHEN '1' THEN 'regular' WHEN '2' THEN 'postemporada' ELSE \"tipo_fase\" END".to_string(),
            ),
            ("tienda", "tipo") => Some(
                "CASE \"tipo\" WHEN 1 THEN 'Online' WHEN 2 THEN 'Física' WHEN 3 THEN 'Online y física' ELSE '' END".to_string(),
            ),
            ("tienda", "rango_precio") => Some(
                "CASE \"rango_precio\" WHEN 1 THEN 'Económico' WHEN 2 THEN 'Medio' WHEN 3 THEN 'Premium' ELSE '' END".to_string(),
            ),
            ("tienda", "productos") if tiene("vende_botines") => Some(
                "RTRIM(CASE WHEN \"vende_botines\" THEN 'Botines, ' ELSE '' END
                    || CASE WHEN \"vende_camisetas\" THEN 'Camisetas, ' ELSE '' END
                    || CASE WHEN \"vende_pelotas\" THEN 'Pelotas, ' ELSE '' END
                    || CASE WHEN \"vende_equipamiento\" THEN 'Equipamiento, ' ELSE '' END
                    || CASE WHEN \"vende_accesorios\" THEN 'Accesorios, ' ELSE '' END, ', ')"
                    .to_string(),
            ),
            // Lo que aquí no tiene columna propia queda escrito en las notas.
            ("tienda", "notas") if tiene("direccion") => Some(
                "TRIM(IFNULL(\"notas\", '')
                    || CASE WHEN IFNULL(\"direccion\", '') <> '' THEN char(10) || 'Dirección: ' || \"direccion\" ELSE '' END
                    || CASE WHEN IFNULL(\"whatsapp\", '') <> '' THEN char(10) || 'WhatsApp: ' || \"whatsapp\" ELSE '' END
                    || CASE WHEN IFNULL(\"email\", '') <> '' THEN char(10) || 'Email: ' || \"email\" ELSE '' END
                    || CASE WHEN \"mercadopago\" THEN char(10) || 'Acepta Mercado Pago' ELSE '' END
                    || CASE WHEN \"rating\" > 0 THEN char(10) || 'Rating: ' || \"rating\" ELSE '' END, char(10))"
                    .to_string(),
            ),
            ("tienda", "created_at") if tiene("fecha_agregado") => {
                Some("\"fecha_agregado\"".to_string())
            }
            ("media", "tipo") => Some(
                "CASE \"tipo\" WHEN 2 THEN 'foto' WHEN 3 THEN 'articulo' WHEN 4 THEN 'audio' ELSE 'video' END".to_string(),
            ),
            ("media", "titulo") => Some("IFNULL(\"titulo\", '')".to_string()),
            ("media", "partido_id") => Some(
                "CASE WHEN \"partido_id\" IN (SELECT id FROM legacy.partido) THEN \"partido_id\" END".to_string(),
            ),
            ("amigo", "goles" | "asistencias" | "partidos") if tiene(&format!("{columna}_total")) => {
                Some(format!("\"{columna}_total\""))
            }
            ("amigo", "mejor_rendimiento") => {
                Some("CAST(ROUND(\"mejor_rendimiento\") AS INTEGER)".to_string())
            }
            ("notificacion", "titulo") => Some(
                "CASE \"tipo\" WHEN 'lesion' THEN 'Lesión' WHEN 'finanza' THEN 'Finanza' WHEN 'torneo' THEN 'Torneo' WHEN 'cumpleanos' THEN 'Cumpleaños' ELSE 'General' END".to_string(),
            ),
            ("equipo", "tipo_futbol") if tiene("tipo_futbol") => Some(
                "CASE \"tipo_futbol\" WHEN 5 THEN 0 WHEN 7 THEN 1 WHEN 8 THEN 2 WHEN 11 THEN 3 ELSE \"tipo_futbol\" END".to_string(),
            ),
            ("equipo", "partido_id") if tiene("partido_id") => Some(
                "CASE WHEN \"partido_id\" IS NULL OR \"partido_id\" <= 0 THEN NULL ELSE \"partido_id\" END"
                    .to_string(),
            ),
            ("partido", "formato_partido") if tiene("formato_partido") => Some(
                "replace(replace(\"formato_partido\", 'Fútbol ', 'F'), 'Futbol ', 'F')".to_string(),
            ),
            // MiFutbolC guarda 0/NULL como "sin tarjeta"; aquí solo valen 1..=3.
            ("partido", "tarjeta") if tiene("tarjeta") => Some(
                "CASE WHEN \"tarjeta\" IN (2, 3) THEN \"tarjeta\" ELSE 1 END".to_string(),
            ),
            ("cancha", "cantidad_canchas") if tiene("cantidad_canchas") => Some(
                "CASE WHEN \"cantidad_canchas\" IS NULL OR \"cantidad_canchas\" < 1 THEN 1 ELSE \"cantidad_canchas\" END"
                    .to_string(),
            ),
            ("lesion", "estado") if tiene("estado") => Some(
                "UPPER(\"estado\")".to_string(),
            ),
            ("lesion", "fecha") if tiene("fecha") => Some(
                "CASE WHEN \"fecha\" LIKE '__/__/____%'
                      THEN substr(\"fecha\", 7, 4) || '-' || substr(\"fecha\", 4, 2) || '-'
                           || substr(\"fecha\", 1, 2) || substr(\"fecha\", 11)
                      ELSE \"fecha\" END"
                    .to_string(),
            ),
            _ => {
                if tiene(columna) {
                    Some(format!("\"{columna}\""))
                } else {
                    None
                }
            }
        };
        if let Some(expresion) = expresion {
            columnas_destino.push(columna.clone());
            expresiones.push(expresion);
        }
    }
    (columnas_destino, expresiones)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn crear_legacy(ruta: &Path) {
        let legacy = Connection::open(ruta).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE camiseta (id INTEGER PRIMARY KEY, nombre TEXT, activa INTEGER, sorteada INTEGER);
                 CREATE TABLE botin (id INTEGER PRIMARY KEY, nombre TEXT, activa INTEGER, sorteada INTEGER);
                 CREATE TABLE cancha (id INTEGER PRIMARY KEY, nombre TEXT, localidad TEXT, activa INTEGER);
                 CREATE TABLE partido (
                    id INTEGER PRIMARY KEY, cancha_id INTEGER, camiseta_id INTEGER, botin_id INTEGER,
                    fecha_hora TEXT, precio INTEGER, goles INTEGER, asistencias INTEGER,
                    resultado INTEGER, rendimiento_general INTEGER, clima INTEGER, dia INTEGER,
                    tipo_partido INTEGER, formato_partido TEXT, tarjeta INTEGER
                 );
                 CREATE TABLE lesion (
                    id INTEGER PRIMARY KEY, jugador TEXT, tipo TEXT, descripcion TEXT, fecha TEXT,
                    camiseta_id INTEGER, estado TEXT, partido_id INTEGER
                 );
                 CREATE TABLE financiamiento (
                    id INTEGER PRIMARY KEY, fecha TEXT, tipo INTEGER, categoria INTEGER,
                    descripcion TEXT, monto REAL
                 );
                 INSERT INTO camiseta VALUES (1, 'Titular', 1, 0);
                 INSERT INTO botin VALUES (1, 'Predator', 1, 0);
                 INSERT INTO cancha VALUES (1, 'Sur', 'Quilmes', 1);
                 INSERT INTO partido VALUES (10, 1, 1, 1, '2026-03-01 20:00', 15000, 2, 1, 1, 8, 1, 2, 1, 'Futbol 7', 0);
                 INSERT INTO lesion VALUES (5, 'Ana', 'Esguince', 'Tobillo', '15/03/2026 18:30', 1, 'ACTIVA', 10);
                 CREATE TABLE partido_meta (partido_id INTEGER PRIMARY KEY, favorito INTEGER DEFAULT 0);
                 CREATE TABLE partido_tag (id INTEGER PRIMARY KEY AUTOINCREMENT, partido_id INTEGER NOT NULL, tag TEXT NOT NULL);
                 CREATE TABLE settings (id INTEGER PRIMARY KEY, theme INTEGER, language INTEGER, mode INTEGER, text_size INTEGER, image_viewer TEXT, botin_predeterminado INTEGER);
                 INSERT INTO partido_meta VALUES (10, 1);
                 INSERT INTO partido_tag (partido_id, tag) VALUES (10, 'Partidazo');
                 INSERT INTO settings VALUES (1, 4, 1, 2, 2, 'visor', 1);
                 INSERT INTO financiamiento VALUES (7, '2026-03-01', 1, 5, 'Alquiler', 15000.5);",
            )
            .unwrap();
    }

    #[test]
    fn copies_legacy_images_without_touching_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let c = dir.path().join("MiFutbolC");
        std::fs::create_dir_all(c.join("images")).unwrap();
        std::fs::create_dir_all(c.join("Imagenes").join("sub")).unwrap();
        std::fs::write(c.join("images").join("camiseta_1.png"), b"png").unwrap();
        std::fs::write(c.join("Imagenes").join("estudio_5.pdf"), b"%PDF").unwrap();
        std::fs::write(c.join("Imagenes").join("repetida.jpg"), b"nueva").unwrap();
        let db = c.join("mifutbol.db");
        std::fs::write(&db, b"").unwrap();
        let destino = dir.path().join("Rust").join("Imagenes");
        std::fs::create_dir_all(&destino).unwrap();
        std::fs::write(destino.join("repetida.jpg"), b"vieja").unwrap();

        assert_eq!(copiar_imagenes(&db, &destino).unwrap(), 2);
        assert_eq!(
            std::fs::read(destino.join("camiseta_1.png")).unwrap(),
            b"png"
        );
        assert_eq!(
            std::fs::read(destino.join("estudio_5.pdf")).unwrap(),
            b"%PDF"
        );
        assert_eq!(
            std::fs::read(destino.join("repetida.jpg")).unwrap(),
            b"vieja"
        );
        assert!(!destino.join("sub").exists(), "solo archivos");
        // El origen queda intacto y repetir no copia nada.
        assert_eq!(
            std::fs::read(c.join("Imagenes").join("repetida.jpg")).unwrap(),
            b"nueva"
        );
        assert_eq!(copiar_imagenes(&db, &destino).unwrap(), 0);
    }

    #[test]
    fn rejects_empty_path_and_non_legacy() {
        let mut db = Database::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            importar(db.conn_mut(), &dir.path().join("nope.db")),
            Err(ImportError::NoExiste(_))
        ));

        let vacia = dir.path().join("vacia.db");
        Connection::open(&vacia).unwrap();
        assert!(matches!(
            importar(db.conn_mut(), &vacia),
            Err(ImportError::EsquemaInvalido)
        ));
    }

    #[test]
    fn imports_and_converts_legacy_data() {
        let dir = tempfile::tempdir().unwrap();
        // Espacios y % en la ruta, como "Lenguaje C" en la carpeta real.
        let carpeta = dir.path().join("Mi Futbol 100%");
        std::fs::create_dir_all(&carpeta).unwrap();
        let ruta = carpeta.join("legacy.db");
        crear_legacy(&ruta);
        let original = std::fs::read(&ruta).unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let resumen = importar(db.conn_mut(), &ruta).unwrap();
        assert!(resumen.total() >= 6);
        // La copia masiva no llena el historial de deshacer y lo deja reactivado.
        let (historial, suspendido): (i64, i64) = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM undo_historial), suspendido FROM undo_control",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((historial, suspendido), (0, 0));
        assert_eq!(
            std::fs::read(&ruta).unwrap(),
            original,
            "el origen no cambia"
        );
        let solo_lectura = Connection::open_in_memory().unwrap();
        solo_lectura
            .execute("ATTACH DATABASE ?1 AS l", params![uri_solo_lectura(&ruta)])
            .unwrap();
        assert!(
            solo_lectura
                .execute("INSERT INTO l.camiseta (nombre) VALUES ('x')", [])
                .is_err(),
            "la base adjunta es de solo lectura"
        );
        assert!(
            resumen.advertencias.is_empty(),
            "{:?}",
            resumen.advertencias
        );

        let precio: i64 = db
            .conn()
            .query_row(
                "SELECT precio_centavos FROM partido WHERE id = 10",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(precio, 1_500_000);

        let tarjeta: i64 = db
            .conn()
            .query_row("SELECT tarjeta FROM partido WHERE id = 10", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(tarjeta, 1, "tarjeta 0 de MiFutbolC es 'sin tarjeta'");

        let fecha: String = db
            .conn()
            .query_row("SELECT fecha_hora FROM partido WHERE id = 10", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(fecha, "2026-03-01 20:00:00");

        let mes: String = db
            .conn()
            .query_row("SELECT mes_anio FROM partido WHERE id = 10", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(mes, "2026-03");

        let lesion: String = db
            .conn()
            .query_row("SELECT fecha FROM lesion WHERE id = 5", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(lesion, "2026-03-15 18:30:00");

        let monto: i64 = db
            .conn()
            .query_row(
                "SELECT monto_centavos FROM financiamiento WHERE id = 7",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(monto, 1_500_050);
    }

    #[test]
    fn rejects_non_empty_destination() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("legacy.db");
        crear_legacy(&ruta);
        let mut db = Database::open_in_memory().unwrap();
        db.conn()
            .execute("INSERT INTO camiseta (nombre) VALUES ('Local')", [])
            .unwrap();
        assert!(matches!(
            importar(db.conn_mut(), &ruta),
            Err(ImportError::DestinoConDatos)
        ));
    }

    #[test]
    fn imports_ported_modules_and_replaces_seeded_rows() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("legacy.db");
        crear_legacy(&ruta);
        // Tablas tal como las crea MiFutbolC (db.c).
        Connection::open(&ruta)
            .unwrap()
            .execute_batch(
                "CREATE TABLE bienestar_habito (id INTEGER PRIMARY KEY AUTOINCREMENT, fecha TEXT NOT NULL, dormi_bien INTEGER DEFAULT 0, hidratacion INTEGER DEFAULT 0, alcohol INTEGER DEFAULT 0, estado_animico TEXT DEFAULT '', nervios INTEGER DEFAULT 0, confianza INTEGER DEFAULT 0, motivacion INTEGER DEFAULT 0, notas TEXT DEFAULT '', tipo_diario TEXT DEFAULT '');
                 CREATE TABLE bienestar_salud (id INTEGER PRIMARY KEY CHECK (id = 1), altura_cm REAL DEFAULT NULL, peso_kg REAL DEFAULT NULL, tipo_sangre TEXT DEFAULT '', ultima_revision TEXT DEFAULT '', medidas TEXT DEFAULT '', notas TEXT DEFAULT '');
                 CREATE TABLE coleccion (id INTEGER PRIMARY KEY AUTOINCREMENT, nombre TEXT NOT NULL UNIQUE, descripcion TEXT DEFAULT '', fecha_creacion TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
                 CREATE TABLE inventario_item (id INTEGER PRIMARY KEY AUTOINCREMENT, tipo INTEGER NOT NULL, nombre TEXT DEFAULT '', estado INTEGER NOT NULL DEFAULT 0, valor REAL DEFAULT 0, fecha_compra TEXT DEFAULT '', camiseta_id INTEGER UNIQUE);
                 CREATE TABLE coleccion_inventario (coleccion_id INTEGER NOT NULL, inventario_id INTEGER NOT NULL, fecha_asociacion TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(coleccion_id, inventario_id));
                 CREATE TABLE ia_config (id INTEGER PRIMARY KEY, nivel_intervencion INTEGER NOT NULL DEFAULT 2, ultima_alerta INTEGER NOT NULL DEFAULT 0, ultimo_riesgo REAL NOT NULL DEFAULT 0);
                 INSERT INTO bienestar_habito (fecha, dormi_bien, confianza) VALUES ('2026-03-02', 1, 8);
                 INSERT INTO bienestar_salud (id, altura_cm, peso_kg, tipo_sangre) VALUES (1, 178, 74.5, 'O+');
                 INSERT INTO coleccion (id, nombre) VALUES (1, 'Equipamiento actual'), (2, 'Historico'), (3, 'Vendidos'), (4, 'Retro');
                 INSERT INTO inventario_item (id, tipo, nombre, estado, valor, camiseta_id) VALUES (1, 1, '', 1, 0, 1), (2, 3, 'Canilleras', 0, 2500, NULL);
                 INSERT INTO coleccion_inventario (coleccion_id, inventario_id) VALUES (4, 1), (1, 2);
                 INSERT INTO ia_config (id, nivel_intervencion) VALUES (1, 3);",
            )
            .unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let resumen = importar(db.conn_mut(), &ruta).unwrap();
        assert!(
            resumen.advertencias.is_empty(),
            "{:?}",
            resumen.advertencias
        );
        let consulta =
            |sql: &str| -> i64 { db.conn().query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(
            consulta("SELECT COUNT(*) FROM bienestar_habito WHERE confianza = 8"),
            1
        );
        assert_eq!(
            consulta("SELECT COUNT(*) FROM bienestar_salud WHERE tipo_sangre = 'O+'"),
            1
        );
        // Las 3 colecciones sembradas se reemplazan por las 4 del origen, sin duplicar.
        assert_eq!(consulta("SELECT COUNT(*) FROM coleccion"), 4);
        assert_eq!(consulta("SELECT COUNT(*) FROM coleccion_inventario"), 2);
        assert_eq!(
            consulta("SELECT camiseta_id FROM inventario_item WHERE id = 1"),
            1
        );
        assert_eq!(
            consulta("SELECT nivel_intervencion FROM ia_config WHERE id = 1"),
            3
        );
    }

    #[test]
    fn imports_remaining_wellness_tables() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("legacy.db");
        crear_legacy(&ruta);
        // SQL exacto de db.c (MiFutbolC).
        Connection::open(&ruta)
            .unwrap()
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS bienestar_objetivo ( id INTEGER PRIMARY KEY AUTOINCREMENT, nombre TEXT NOT NULL, fecha_inicio TEXT NOT NULL, fecha_fin TEXT NOT NULL, estado TEXT NOT NULL DEFAULT 'Activo', notas TEXT DEFAULT '');
                 CREATE TABLE IF NOT EXISTS bienestar_plan_entrenamiento ( id INTEGER PRIMARY KEY AUTOINCREMENT, objetivo_id INTEGER NOT NULL, frecuencia_semanal INTEGER NOT NULL, rutina_semanal TEXT NOT NULL, notas TEXT DEFAULT '', FOREIGN KEY(objetivo_id) REFERENCES bienestar_objetivo(id));
                 CREATE TABLE IF NOT EXISTS bienestar_entrenamiento ( id INTEGER PRIMARY KEY AUTOINCREMENT, fecha TEXT NOT NULL, tipo TEXT NOT NULL, duracion_min INTEGER NOT NULL, intensidad INTEGER NOT NULL, omitido INTEGER DEFAULT 0, notas TEXT DEFAULT '');
                 CREATE TABLE IF NOT EXISTS bienestar_ejercicio ( id INTEGER PRIMARY KEY AUTOINCREMENT, nombre TEXT NOT NULL, grupo_muscular TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS bienestar_entrenamiento_ejercicio ( id INTEGER PRIMARY KEY AUTOINCREMENT, entrenamiento_id INTEGER NOT NULL, ejercicio_id INTEGER NOT NULL, series INTEGER DEFAULT 0, repeticiones INTEGER DEFAULT 0, tiempo_min INTEGER DEFAULT 0, FOREIGN KEY(entrenamiento_id) REFERENCES bienestar_entrenamiento(id), FOREIGN KEY(ejercicio_id) REFERENCES bienestar_ejercicio(id));
                 CREATE TABLE IF NOT EXISTS bienestar_dia_nutricional ( id INTEGER PRIMARY KEY AUTOINCREMENT, fecha TEXT NOT NULL UNIQUE, hidratacion TEXT NOT NULL, alcohol INTEGER DEFAULT 0, peso_corporal REAL DEFAULT NULL, notas TEXT DEFAULT '');
                 CREATE TABLE IF NOT EXISTS bienestar_control_medico ( id INTEGER PRIMARY KEY AUTOINCREMENT, fecha TEXT NOT NULL, tipo TEXT NOT NULL, profesional TEXT DEFAULT '', resultado TEXT DEFAULT '', notas TEXT DEFAULT '');
                 CREATE TABLE IF NOT EXISTS bienestar_estudio_archivo ( id INTEGER PRIMARY KEY AUTOINCREMENT, control_id INTEGER NOT NULL, nombre_original TEXT NOT NULL, ruta_archivo TEXT NOT NULL, tipo_archivo TEXT DEFAULT '', fecha_subida TEXT NOT NULL, FOREIGN KEY(control_id) REFERENCES bienestar_control_medico(id));
                 CREATE TABLE IF NOT EXISTS bienestar_menu_imagen ( menu_key TEXT PRIMARY KEY, imagen_ruta TEXT DEFAULT '');
                 INSERT INTO bienestar_objetivo VALUES (3, 'Correr 10k', '2026-01-01', '2026-06-01', 'Activo', '');
                 INSERT INTO bienestar_plan_entrenamiento VALUES (1, 3, 4, 'Lunes fuerza', '');
                 INSERT INTO bienestar_entrenamiento VALUES (7, '2026-03-02', 'Fuerza', 60, 7, 0, '');
                 INSERT INTO bienestar_ejercicio VALUES (2, 'Sentadilla', 'Piernas');
                 INSERT INTO bienestar_entrenamiento_ejercicio VALUES (1, 7, 2, 4, 12, 0);
                 INSERT INTO bienestar_dia_nutricional VALUES (1, '2026-03-02', 'Alta', 0, 74.5, '');
                 INSERT INTO bienestar_control_medico VALUES (5, '2026-02-10', 'Clínico', 'Dra. Pérez', 'OK', '');
                 INSERT INTO bienestar_estudio_archivo VALUES (1, 5, 'sangre.pdf', 'Imagenes/estudio_5_20260210.pdf', 'documento', '2026-02-10');
                 INSERT INTO bienestar_menu_imagen VALUES ('salud', 'imagenes/bienestar_salud_20260210.png');",
            )
            .unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let resumen = importar(db.conn_mut(), &ruta).unwrap();
        assert!(
            resumen.advertencias.is_empty(),
            "{:?}",
            resumen.advertencias
        );
        for tabla in [
            "bienestar_objetivo",
            "bienestar_plan_entrenamiento",
            "bienestar_entrenamiento",
            "bienestar_ejercicio",
            "bienestar_entrenamiento_ejercicio",
            "bienestar_dia_nutricional",
            "bienestar_control_medico",
            "bienestar_estudio_archivo",
            "bienestar_menu_imagen",
        ] {
            assert!(
                resumen.tablas.contains(&(tabla.to_string(), 1)),
                "{tabla}: {:?}",
                resumen.tablas
            );
        }
        let plan: String = db
            .conn()
            .query_row(
                "SELECT o.nombre FROM bienestar_plan_entrenamiento p
                   JOIN bienestar_objetivo o ON o.id = p.objetivo_id",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(plan, "Correr 10k");
    }

    #[test]
    fn keeps_seeded_rows_when_legacy_table_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("legacy.db");
        crear_legacy(&ruta);
        Connection::open(&ruta)
            .unwrap()
            .execute_batch("CREATE TABLE coleccion (id INTEGER PRIMARY KEY, nombre TEXT NOT NULL UNIQUE, descripcion TEXT DEFAULT '', fecha_creacion TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);")
            .unwrap();
        let mut db = Database::open_in_memory().unwrap();
        importar(db.conn_mut(), &ruta).unwrap();
        let total: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM coleccion", [], |row| row.get(0))
            .unwrap();
        assert_eq!(total, 3, "las colecciones por defecto siguen");
    }

    /// Tablas con el esquema real de MiFutbolC que aquí tienen otra forma.
    fn crear_legacy_completa(ruta: &Path) {
        crear_legacy(ruta);
        Connection::open(ruta)
            .unwrap()
            .execute_batch(
                "CREATE TABLE usuario (id INTEGER PRIMARY KEY, nombre TEXT NOT NULL);
                 CREATE TABLE equipo (id INTEGER PRIMARY KEY, nombre TEXT, tipo INTEGER, tipo_futbol INTEGER, num_jugadores INTEGER, partido_id INTEGER DEFAULT -1, imagen_ruta TEXT, activa INTEGER DEFAULT 1);
                 CREATE TABLE jugador (id INTEGER PRIMARY KEY, equipo_id INTEGER, nombre TEXT, numero INTEGER, posicion INTEGER, es_capitan INTEGER);
                 CREATE TABLE torneo (id INTEGER PRIMARY KEY, nombre TEXT, tiene_equipo_fijo INTEGER, equipo_fijo_id INTEGER DEFAULT -1, cantidad_equipos INTEGER, tipo_torneo INTEGER, formato_torneo INTEGER);
                 CREATE TABLE equipo_torneo (torneo_id INTEGER, equipo_id INTEGER, PRIMARY KEY(torneo_id, equipo_id));
                 CREATE TABLE temporada (id INTEGER PRIMARY KEY, nombre TEXT, anio INTEGER, fecha_inicio TEXT, fecha_fin TEXT, estado TEXT, descripcion TEXT);
                 CREATE TABLE temporada_fase (id INTEGER PRIMARY KEY, temporada_id INTEGER, nombre TEXT, tipo_fase TEXT, fecha_inicio TEXT, fecha_fin TEXT, descripcion TEXT);
                 CREATE TABLE torneo_temporada (id INTEGER PRIMARY KEY, torneo_id INTEGER, temporada_id INTEGER, fase_id INTEGER, orden_en_temporada INTEGER);
                 CREATE TABLE presupuesto_mensual (id INTEGER PRIMARY KEY, mes_anio TEXT, presupuesto_total INTEGER, limite_gasto INTEGER, alertas_habilitadas INTEGER, fecha_creacion TEXT, fecha_modificacion TEXT);
                 CREATE TABLE quimica_jugador_estadistica (id INTEGER PRIMARY KEY, partido_id INTEGER, jugador TEXT, posicion TEXT DEFAULT '', goles INTEGER DEFAULT 0, asistencias INTEGER DEFAULT 0, asistencias_al_usuario INTEGER DEFAULT 0, comentario TEXT DEFAULT '', companero_asistido TEXT DEFAULT '', asistencias_del_usuario INTEGER DEFAULT 0, rating INTEGER DEFAULT 0);
                 CREATE TABLE tienda (id INTEGER PRIMARY KEY, nombre TEXT, tipo INTEGER, url TEXT, direccion TEXT, telefono TEXT, whatsapp TEXT, instagram TEXT, email TEXT, vende_botines INTEGER, vende_camisetas INTEGER, vende_pelotas INTEGER, vende_equipamiento INTEGER, vende_accesorios INTEGER, rango_precio INTEGER, tiene_envio INTEGER, mercadopago INTEGER, rating INTEGER, favorito INTEGER, notas TEXT, fecha_agregado TEXT);
                 CREATE TABLE media (id INTEGER PRIMARY KEY, partido_id INTEGER DEFAULT 0, tipo INTEGER, titulo TEXT, url TEXT, descripcion TEXT, fecha TEXT);
                 CREATE TABLE amigo (id INTEGER PRIMARY KEY, nombre TEXT, posicion TEXT, goles_total INTEGER, asistencias_total INTEGER, partidos_total INTEGER, mejor_rendimiento REAL, notas TEXT);
                 CREATE TABLE equipamiento_historial (id INTEGER PRIMARY KEY, tipo INTEGER, marca TEXT, modelo TEXT, fecha_compra TEXT, precio REAL, partidos_usados INTEGER, estado_fisico INTEGER, rating INTEGER, notas TEXT, activo INTEGER);
                 CREATE TABLE notificacion (id INTEGER PRIMARY KEY, tipo TEXT, mensaje TEXT, leida INTEGER, fecha TEXT);
                 CREATE TABLE custom_menus (id INTEGER PRIMARY KEY, menu_name TEXT UNIQUE, enabled INTEGER);
                 CREATE TABLE comparacion_historial (id INTEGER PRIMARY KEY, score_a REAL);
                 INSERT INTO usuario VALUES (1, 'Hamer');
                 INSERT INTO equipo VALUES (1, 'Xd2', 0, 1, 7, -1, '', 1);
                 INSERT INTO jugador VALUES (25, 1, 'hamer', 10, 3, 1), (26, 1, 'Juani', 7, 2, 0);
                 INSERT INTO torneo VALUES (1, 'Liga', 0, -1, 10, 0, 3), (2, 'Copa', 1, 1, 10, 1, 2), (3, 'Potrero', 1, 1, 10, 2, 5);
                 INSERT INTO equipo_torneo VALUES (2, 1);
                 INSERT INTO temporada VALUES (2, '2026', 2026, '2026-01-01', '2026-12-31', 'Activa', '');
                 INSERT INTO temporada_fase VALUES (4, 2, 'Pretemporada', '0', '2026-01-01', '2026-02-28', 'x'), (5, 2, 'Temporada Regular', '1', '2026-03-01', '2026-11-30', 'x'), (6, 2, 'Postemporada', '2', '2026-12-01', '2026-12-31', 'x');
                 INSERT INTO torneo_temporada VALUES (1, 2, 2, 4, 1), (2, 2, 2, 5, 2);
                 INSERT INTO presupuesto_mensual VALUES (1, '2026-03', 50000, 40000, 1, '2026-03-01', '2026-03-01');
                 INSERT INTO quimica_jugador_estadistica (id, partido_id, jugador, goles, asistencias, comentario, companero_asistido, rating) VALUES
                    (1, 10, 'Juani', 2, 0, '', '', 0), (2, 10, '', 5, 4, '', 'Lancellotti', 0), (3, 10, 'Juani', 1, 1, 'Nada mas', 'Kiwi', 8);
                 INSERT INTO tienda VALUES (1, 'Sur', 3, NULL, 'Mitre 10', '', '', '', '', 1, 0, 1, 0, 0, 2, 1, 1, 4, 1, 'Buena', '2026-01-02 10:00:00');
                 INSERT INTO media VALUES (1, 0, 4, NULL, NULL, NULL, NULL), (2, 10, 2, 'Gol', 'u', '', '2026-01-01');
                 INSERT INTO amigo VALUES (1, 'Leo', '', 9, 8, 7, 8.6, '');
                 INSERT INTO equipamiento_historial VALUES (1, 4, 'Nike', '', '', 1500.5, 3, 2, 0, '', 1);
                 INSERT INTO notificacion VALUES (1, 'lesion', 'Ana', 1, '2026-01-01 10:00:00');
                 INSERT INTO custom_menus VALUES (1, 'torneos', 0), (2, 'logros', 1);
                 INSERT INTO comparacion_historial VALUES (1, 1.5);
                 ALTER TABLE settings ADD COLUMN acento INTEGER DEFAULT 0;
                 UPDATE settings SET acento = 3;",
            )
            .unwrap();
    }

    #[test]
    fn convierte_las_tablas_que_en_c_tienen_otra_forma() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("legacy.db");
        crear_legacy_completa(&ruta);
        let mut db = Database::open_in_memory().unwrap();
        let resumen = importar(db.conn_mut(), &ruta).unwrap();
        // Una fila por texto, con las columnas separadas por «|».
        let filas = |sql: &str| -> Vec<String> {
            let mut stmt = db.conn().prepare(sql).unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };

        // C: 0 = ida y vuelta, 1 = solo ida. Aquí es al revés.
        assert_eq!(
            filas(
                "SELECT nombre || '|' || tipo_torneo || '|' || cantidad_equipos || '|' || IFNULL(equipo_fijo_id, '-') FROM torneo ORDER BY id"
            ),
            ["Liga|1|0|-", "Copa|0|1|1", "Potrero|2|0|1"]
        );
        assert_eq!(
            filas("SELECT torneo_id || '|' || equipo_id FROM equipo_torneo"),
            ["2|1"]
        );
        assert_eq!(
            filas("SELECT temporada_id || '|' || torneo_id FROM torneo_temporada"),
            ["2|2"]
        );
        assert_eq!(
            filas("SELECT tipo FROM temporada_fase ORDER BY id"),
            ["pretemporada", "regular", "postemporada"]
        );
        assert_eq!(
            filas(
                "SELECT presupuesto_total_centavos || '|' || limite_gasto_centavos FROM presupuesto_mensual"
            ),
            ["5000000|4000000"]
        );
        assert_eq!(
            filas(
                "SELECT tipo || '|' || productos || '|' || rango_precio || '|' || url || '|' || created_at FROM tienda"
            ),
            ["Online y física|Botines, Pelotas|Medio||2026-01-02 10:00:00"]
        );
        assert_eq!(
            filas("SELECT notas FROM tienda"),
            ["Buena\nDirección: Mitre 10\nAcepta Mercado Pago\nRating: 4"]
        );
        assert_eq!(
            filas(
                "SELECT tipo || '|' || titulo || '|' || IFNULL(partido_id, '-') || '|' || (fecha <> '') FROM media ORDER BY id"
            ),
            ["audio||-|1", "foto|Gol|10|1"]
        );
        assert_eq!(
            filas(
                "SELECT goles || '|' || asistencias || '|' || partidos || '|' || mejor_rendimiento FROM amigo"
            ),
            ["9|8|7|9"]
        );
        assert_eq!(
            filas("SELECT precio_centavos || '|' || rating FROM equipamiento_historial"),
            ["150050|1"]
        );
        assert_eq!(
            filas("SELECT titulo || '|' || mensaje || '|' || leida FROM notificacion"),
            ["Lesión|Ana|1"]
        );
        assert_eq!(
            filas("SELECT menu_name FROM custom_menus WHERE enabled = 0"),
            ["torneos"]
        );
        assert_eq!(filas("SELECT CAST(acento AS TEXT) FROM settings"), ["3"]);
        assert_eq!(
            filas("SELECT CAST(suspendido AS TEXT) FROM undo_control"),
            ["0"]
        );

        // Química: el usuario con cada compañero, con totales; quien no está en
        // ningún equipo entra en uno inactivo.
        assert_eq!(
            filas(
                "SELECT j1.nombre || '|' || j2.nombre || '|' || e.activa || '|' || q.partidos || '|'
                        || q.victorias || '|' || q.goles || '|' || q.asistencias || '|' || q.comentario
                   FROM quimica_jugador_estadistica q JOIN jugador j1 ON j1.id = q.jugador1_id
                   JOIN jugador j2 ON j2.id = q.jugador2_id JOIN equipo e ON e.id = j2.equipo_id
                  ORDER BY q.id"
            ),
            [
                "hamer|Juani|1|1|1|3|1|Nada mas · Asistió a Kiwi · Rating 8",
                "hamer|Lancellotti|0|1|1|5|4|"
            ]
        );

        let avisos = resumen.advertencias.join("\n");
        for esperado in ["Potrero", "Lancellotti", "comparacion_historial (1)"] {
            assert!(avisos.contains(esperado), "falta {esperado}: {avisos}");
        }
        assert!(!avisos.contains("foráneas"), "{avisos}");
        assert!(
            resumen
                .tablas
                .contains(&("quimica_jugador_estadistica".to_string(), 3))
        );
    }

    #[test]
    fn busca_las_imagenes_en_documentos_y_avisa_de_las_que_faltan() {
        let dir = tempfile::tempdir().unwrap();
        let origen = dir
            .path()
            .join("Documentos")
            .join("MiFutbolC")
            .join("Imagenes");
        std::fs::create_dir_all(&origen).unwrap();
        std::fs::write(origen.join("camiseta_1.jpg"), b"jpg").unwrap();
        let datos = dir
            .path()
            .join("AppData")
            .join("data")
            .join("mifutbol_Ana.db");
        let destino = dir
            .path()
            .join("Documentos")
            .join("MiFutbolGPUI")
            .join("Imagenes");
        assert_eq!(copiar_imagenes(&datos, &destino).unwrap(), 1);

        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO camiseta (nombre, imagen_ruta) VALUES ('A', 'Imagenes/camiseta_1.jpg'), ('B', 'Imagenes/camiseta_2.jpg'), ('C', '');",
            )
            .unwrap();
        assert_eq!(
            imagenes_ausentes(db.conn(), &destino).unwrap(),
            ["Imagenes/camiseta_2.jpg"]
        );
    }
}
