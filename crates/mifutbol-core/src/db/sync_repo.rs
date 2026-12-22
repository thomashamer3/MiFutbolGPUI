//! Parte local de la sincronización con PocketBase según el contrato v2
//! (`MiFutbolServidor/CONTRATO_SYNC.md`): configuración, cola, conflictos,
//! serialización y parseo de payloads, y aplicación de registros remotos.
//!
//! - Cada entidad (cancha, camiseta, botín y partido) tiene una tabla de claves
//!   `(clave JSON, columna local, códec)`: parsear y serializar salen de ahí.
//! - Al subir se parte de `sync_payload` y una clave conocida solo se reescribe
//!   si el valor local difiere del que da parsear el valor preservado (regla de
//!   no degradar).
//! - Lo que viene del servidor se aplica con el deshacer suspendido y con
//!   `sync_control.aplicando = 1`: no entra al Ctrl+Z ni encola nada.

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Map, Value, json};

use super::error::DbError;
use super::partido_repo;
use crate::domain::cancha_codes::{
    decode_superficies, decode_tipos, encode_superficies, encode_tipos,
};
use crate::domain::models::{Superficie, TipoCancha};

/// Versión del contrato que se escribe en `schema_version`.
pub const SCHEMA_VERSION: i64 = 2;

/// UUID v4 generado en SQL (mismo formato que `sync_entidades.c`).
const UUID_SQL: &str = "lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' || \
     substr(hex(randomblob(2)), 2) || '-' || substr('89ab', abs(random()) % 4 + 1, 1) || \
     substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))";

/// Marca local legible (última sincronización en pantalla).
#[must_use]
pub fn ahora_iso() -> String {
    crate::domain::dates::ahora_fmt("%Y-%m-%dT%H:%M:%S")
}

/// Marca UTC del contrato: `YYYY-MM-DDTHH:MM:SS.sssZ` (regla 2).
#[must_use]
pub fn ahora_utc() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

// ------------------------------------------------------------ Configuración

/// Valor de `sync_config` (vacío si no existe).
pub fn config_get(conn: &Connection, clave: &str) -> Result<String, DbError> {
    Ok(conn
        .query_row(
            "SELECT COALESCE(valor, '') FROM sync_config WHERE clave = ?1",
            [clave],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

/// Guarda un valor de `sync_config`.
pub fn config_set(conn: &Connection, clave: &str, valor: &str) -> Result<(), DbError> {
    conn.execute(
        "INSERT INTO sync_config (clave, valor, actualizado_en)
         VALUES (?1, ?2, datetime('now','localtime'))
         ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor,
                                          actualizado_en = excluded.actualizado_en",
        params![clave, valor],
    )?;
    Ok(())
}

/// Cursor de bajada de la entidad: (`updated`, `id`) del último registro
/// aplicado, tal como los devolvió PocketBase. Vacíos la primera vez.
pub fn cursor(conn: &Connection, entidad: Entidad) -> Result<(String, String), DbError> {
    Ok((
        config_get(conn, &format!("cursor_updated:{}", entidad.coleccion()))?,
        config_get(conn, &format!("cursor_id:{}", entidad.coleccion()))?,
    ))
}

fn guardar_cursor(
    conn: &Connection,
    entidad: Entidad,
    updated: &str,
    id: &str,
) -> Result<(), DbError> {
    config_set(
        conn,
        &format!("cursor_updated:{}", entidad.coleccion()),
        updated,
    )?;
    config_set(conn, &format!("cursor_id:{}", entidad.coleccion()), id)
}

/// Olvida los cursores de todas las colecciones (otra sesión, otro servidor).
pub fn borrar_cursores(conn: &Connection) -> Result<(), DbError> {
    conn.execute("DELETE FROM sync_config WHERE clave LIKE 'cursor%'", [])?;
    Ok(())
}

/// Suspende (o reanuda) el deshacer y la cola: lo que se escribe no es una
/// acción del usuario.
fn modo_remoto(conn: &Connection, activo: bool) -> Result<(), DbError> {
    let valor = i64::from(activo);
    conn.execute(
        "UPDATE undo_control SET suspendido = ?1 WHERE id = 1",
        [valor],
    )?;
    conn.execute(
        "UPDATE sync_control SET aplicando = ?1 WHERE id = 1",
        [valor],
    )?;
    Ok(())
}

/// Antes de sincronizar: uuid para las filas nuevas (y para su entrada en la
/// cola) y encola las filas que el servidor nunca confirmó (`sync_base` nulo).
pub fn preparar(conn: &mut Connection) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    modo_remoto(&tx, true)?;
    for entidad in Entidad::TODAS {
        let tabla = entidad.tabla();
        tx.execute(
            &format!("UPDATE {tabla} SET uuid = {UUID_SQL} WHERE uuid IS NULL OR TRIM(uuid) = ''"),
            [],
        )?;
        tx.execute(
            &format!(
                "UPDATE sync_dirty SET uuid = (SELECT uuid FROM {tabla} WHERE id = sync_dirty.partido_id)
                  WHERE entidad = ?1 AND (uuid IS NULL OR TRIM(uuid) = '')"
            ),
            [tabla],
        )?;
    }
    // Filas borradas antes de tener uuid: nunca llegaron al servidor.
    tx.execute(
        "DELETE FROM sync_dirty WHERE uuid IS NULL OR TRIM(uuid) = ''",
        [],
    )?;
    encolar(&tx, "sync_base IS NULL")?;
    modo_remoto(&tx, false)?;
    tx.commit()?;
    Ok(())
}

/// Encola las filas que cumplen `condicion` y no tienen pendiente, con la marca
/// de su última versión (no la de ahora: encolar no es modificar).
fn encolar(conn: &Connection, condicion: &str) -> Result<usize, DbError> {
    let mut total = 0;
    for entidad in Entidad::TODAS {
        let tabla = entidad.tabla();
        let sin_marcador = entidad
            .marcador()
            .map_or_else(String::new, |nombre| format!("AND nombre <> '{nombre}'"));
        total += conn.execute(
            &format!(
                "INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
                 SELECT ?1, id, uuid, 'upsert', 'pendiente',
                        COALESCE(NULLIF(actualizado_en, ''), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                   FROM {tabla} t
                  WHERE {condicion} {sin_marcador} AND uuid IS NOT NULL AND TRIM(uuid) <> ''
                    AND NOT EXISTS (SELECT 1 FROM sync_dirty d
                                     WHERE d.entidad = ?1 AND d.uuid = t.uuid)"
            ),
            [tabla],
        )?;
    }
    Ok(total)
}

/// Encola todas las filas con uuid ("Subir todo"): las que no cambiaron desde la
/// última sync no viajan.
pub fn encolar_todos(conn: &Connection) -> Result<usize, DbError> {
    encolar(conn, "1")
}

// --------------------------------------------------------------- Entidades

/// Entidad sincronizada. El orden de [`Entidad::TODAS`] es el del contrato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entidad {
    /// `canchas_sync`.
    Cancha,
    /// `camisetas_sync`.
    Camiseta,
    /// `botines_sync`.
    Botin,
    /// `partidos_sync`.
    Partido,
}

/// Columna de `partido_meta` que viaja con el partido.
const FAVORITO: &str = "partido_meta.favorito";

/// Conversión entre una clave JSON del contrato y su columna local.
#[derive(Debug, Clone, Copy)]
enum Codec {
    /// string, defecto `""`.
    Texto,
    /// integer con defecto.
    Entero(i64),
    /// integer|null; local `-1` = null.
    EnteroNulo,
    /// integer|null; local `NULL`.
    EnteroOpcional,
    /// number|null; local `REAL` o `NULL`.
    Real,
    /// boolean con defecto; local 0/1.
    Bool(bool),
    /// boolean|null; local 1 = sí, 2 = no, 0 = null (sección 3.11).
    TriEstado,
    /// Texto canónico ↔ código local; null o desconocido = código por defecto.
    Enum(&'static [(i64, &'static str)], i64),
    /// `futbol_N`|null ↔ "F5"/"F7"/"F8"/"F11".
    Formato,
    /// `YYYY-MM-DDTHH:MM` ↔ `YYYY-MM-DD HH:MM:SS` (regla 3).
    FechaHora,
    /// Etiquetas separadas por coma sin espacios.
    Tags,
    /// array<tipo_cancha> ↔ código de C (`cancha_codes`).
    Tipos,
    /// array<superficie> ↔ código de C.
    Superficies,
    /// uuid ↔ id local de la tabla; el marcador es la fila "Sin X" de una FK NOT NULL.
    Relacion(&'static str, Option<&'static str>),
}

type Clave = (&'static str, &'static str, Codec);

const RESULTADO: &[(i64, &str)] = &[(1, "victoria"), (2, "empate"), (3, "derrota")];
const TIPO_PARTIDO: &[(i64, &str)] = &[(1, "amistoso"), (2, "torneo"), (3, "entrenamiento")];
const TARJETA: &[(i64, &str)] = &[(1, "ninguna"), (2, "amarilla"), (3, "roja")];
const ESTADO_CANCHA: &[(i64, &str)] = &[
    (1, "excelente"),
    (2, "buena"),
    (3, "regular"),
    (4, "mala"),
    (5, "pesima"),
];
const CLIMA: &[(i64, &str)] = &[
    (1, "despejado"),
    (2, "nublado"),
    (3, "lluvia"),
    (4, "ventoso"),
    (5, "mucho_calor"),
    (6, "mucho_frio"),
    (7, "frio"),
    (8, "calor"),
    (9, "llovizna_leve"),
    (10, "lluvia_moderada"),
    (11, "lluvia_fuerte"),
    (12, "cancha_inundada"),
];
const DIA: &[(i64, &str)] = &[
    (1, "madrugada"),
    (2, "manana"),
    (3, "mediodia"),
    (4, "tarde"),
    (5, "atardecer"),
    (6, "noche"),
];
/// `parcial` no existe en R: degrada a `no_se` (código 2, el defecto).
const TECHADA: &[(i64, &str)] = &[(1, "si"), (0, "no"), (2, "no_se")];
const TIPOS_CANCHA: &[(i64, &str)] = &[
    (5, "futbol_5"),
    (7, "futbol_7"),
    (8, "futbol_8"),
    (11, "futbol_11"),
    (99, "otro"),
];
/// `tierra` no existe en R: degrada a `otra` al parsear.
const SUPERFICIES: &[(i64, &str)] = &[
    (1, "natural"),
    (2, "sintetico"),
    (3, "cemento"),
    (4, "otra"),
];
const FORMATOS: &[(&str, &str)] = &[
    ("F5", "futbol_5"),
    ("F7", "futbol_7"),
    ("F8", "futbol_8"),
    ("F11", "futbol_11"),
];

const CLAVES_CANCHA: &[Clave] = &[
    ("nombre", "nombre", Codec::Texto),
    ("telefono", "telefono", Codec::Texto),
    ("direccion", "direccion", Codec::Texto),
    ("localidad", "localidad", Codec::Texto),
    ("latitud", "latitud", Codec::Real),
    ("longitud", "longitud", Codec::Real),
    ("tipo_cancha", "tipo_cancha_codigo", Codec::Tipos),
    ("superficie", "superficie_codigo", Codec::Superficies),
    (
        "techada_estado",
        "techada_estado_codigo",
        Codec::Enum(TECHADA, 2),
    ),
    ("tiene_iluminacion", "tiene_iluminacion", Codec::Bool(false)),
    (
        "horario_apertura_min",
        "horario_apertura_min",
        Codec::EnteroNulo,
    ),
    (
        "horario_cierre_min",
        "horario_cierre_min",
        Codec::EnteroNulo,
    ),
    (
        "precio_hora_dia_centavos",
        "precio_hora_dia_centavos",
        Codec::Entero(0),
    ),
    (
        "precio_hora_noche_centavos",
        "precio_hora_noche_centavos",
        Codec::Entero(0),
    ),
    ("tiene_vestuarios", "tiene_vestuarios", Codec::Bool(false)),
    ("tiene_duchas", "tiene_duchas", Codec::Bool(false)),
    ("tiene_buffet", "tiene_buffet", Codec::Bool(false)),
    (
        "tiene_estacionamiento",
        "tiene_estacionamiento",
        Codec::Bool(false),
    ),
    ("cantidad_canchas", "cantidad_canchas", Codec::Entero(1)),
    ("tiene_grabacion", "tiene_grabacion", Codec::Bool(false)),
    ("tiene_marcador", "tiene_marcador", Codec::TriEstado),
    ("estado", "estado", Codec::Texto),
    ("descripcion", "descripcion", Codec::Texto),
    ("contacto_alt", "contacto_alt", Codec::Texto),
    ("activa", "activa", Codec::Bool(true)),
];

const CLAVES_CAMISETA: &[Clave] = &[
    ("nombre", "nombre", Codec::Texto),
    ("color_principal", "color_principal", Codec::Texto),
    ("color_secundario", "color_secundario", Codec::Texto),
    ("marca", "marca", Codec::Texto),
    ("modelo", "modelo", Codec::Texto),
    ("temporada", "temporada", Codec::Texto),
    ("estado_fisico", "estado_fisico", Codec::Texto),
    ("fecha_compra", "fecha_compra", Codec::Texto),
    ("costo_centavos", "costo_centavos", Codec::Entero(0)),
    ("observaciones", "observaciones", Codec::Texto),
    ("proveedor", "proveedor", Codec::Texto),
    ("fue_regalo", "fue_regalo", Codec::Bool(false)),
    ("regalo_de", "regalo_de", Codec::Texto),
    ("activa", "activa", Codec::Bool(true)),
];

const CLAVES_BOTIN: &[Clave] = &[
    ("nombre", "nombre", Codec::Texto),
    ("marca", "marca", Codec::Texto),
    ("modelo", "modelo", Codec::Texto),
    ("talla", "talla", Codec::Texto),
    ("superficie", "superficie", Codec::Texto),
    ("estado_fisico", "estado_fisico", Codec::Texto),
    ("fecha_compra", "fecha_compra", Codec::Texto),
    ("costo_centavos", "costo_centavos", Codec::Entero(0)),
    ("activa", "activa", Codec::Bool(true)),
];

const CLAVES_PARTIDO: &[Clave] = &[
    ("fecha_hora", "fecha_hora", Codec::FechaHora),
    ("goles", "goles", Codec::Entero(0)),
    ("asistencias", "asistencias", Codec::Entero(0)),
    (
        "cancha_uuid",
        "cancha_id",
        Codec::Relacion("cancha", Some("Sin cancha")),
    ),
    (
        "camiseta_uuid",
        "camiseta_id",
        Codec::Relacion("camiseta", Some("Sin camiseta")),
    ),
    ("botin_uuid", "botin_id", Codec::Relacion("botin", None)),
    ("resultado", "resultado", Codec::Enum(RESULTADO, 0)),
    ("goles_equipo", "goles_equipo", Codec::EnteroNulo),
    ("goles_rival", "goles_rival", Codec::EnteroNulo),
    ("diferencia_gol", "diferencia_gol", Codec::Entero(0)),
    ("goles_en_contra", "goles_en_contra", Codec::Entero(0)),
    (
        "atajaste_todo_el_partido",
        "atajaste_todo_el_partido",
        Codec::TriEstado,
    ),
    ("tipo_partido", "tipo_partido", Codec::Enum(TIPO_PARTIDO, 1)),
    ("rival_nombre", "rival_nombre", Codec::Texto),
    ("tipo_rival", "tipo_rival", Codec::Texto),
    ("formato_partido", "formato_partido", Codec::Formato),
    ("posicion_jugada", "posicion_jugada", Codec::Texto),
    ("minutos_jugados", "minutos_jugados", Codec::Entero(0)),
    (
        "rendimiento_general",
        "rendimiento_general",
        Codec::Entero(0),
    ),
    ("cansancio", "cansancio", Codec::Entero(0)),
    ("estado_animo", "estado_animo", Codec::Entero(0)),
    ("intensidad", "intensidad", Codec::Entero(0)),
    ("esfuerzo_percibido", "esfuerzo_percibido", Codec::Entero(0)),
    ("rating_tecnico", "rating_tecnico", Codec::Entero(0)),
    ("rating_fisico", "rating_fisico", Codec::Entero(0)),
    ("rating_mental", "rating_mental", Codec::Entero(0)),
    ("dolor_fisico", "dolor_fisico", Codec::Entero(0)),
    ("arbitraje_score", "arbitraje_score", Codec::Entero(0)),
    ("arbitraje", "arbitraje", Codec::Texto),
    ("condicion_cancha", "condicion_cancha", Codec::Texto),
    (
        "estado_cancha",
        "estado_cancha",
        Codec::Enum(ESTADO_CANCHA, 0),
    ),
    ("clima", "clima", Codec::Enum(CLIMA, 0)),
    ("dia", "dia", Codec::Enum(DIA, 0)),
    ("tarjeta", "tarjeta", Codec::Enum(TARJETA, 1)),
    ("precio_centavos", "precio_centavos", Codec::Entero(0)),
    ("comentario_personal", "comentario_personal", Codec::Texto),
    ("lo_mejor", "lo_mejor", Codec::Texto),
    ("que_mejorar", "que_mejorar", Codec::Texto),
    ("eventos_clave", "eventos_clave", Codec::Texto),
    ("tags", "tags", Codec::Tags),
    ("goles_detalle", "goles_detalle", Codec::Texto),
    ("asistencias_detalle", "asistencias_detalle", Codec::Texto),
    ("temperatura_c", "temperatura_c", Codec::Real),
    ("apparent_temp_c", "apparent_temp_c", Codec::Real),
    ("precip_mm", "precip_mm", Codec::Real),
    ("wind_kmh", "wind_kmh", Codec::Real),
    ("weather_code", "weather_code", Codec::EnteroOpcional),
    ("clima_json", "clima_json", Codec::Texto),
    ("favorito", FAVORITO, Codec::Bool(false)),
];

impl Entidad {
    /// Orden de bajada y subida (regla 7).
    pub const TODAS: [Self; 4] = [Self::Cancha, Self::Camiseta, Self::Botin, Self::Partido];

    /// Tabla local.
    #[must_use]
    pub const fn tabla(self) -> &'static str {
        match self {
            Self::Cancha => "cancha",
            Self::Camiseta => "camiseta",
            Self::Botin => "botin",
            Self::Partido => "partido",
        }
    }

    /// Colección de PocketBase.
    #[must_use]
    pub const fn coleccion(self) -> &'static str {
        match self {
            Self::Cancha => "canchas_sync",
            Self::Camiseta => "camisetas_sync",
            Self::Botin => "botines_sync",
            Self::Partido => "partidos_sync",
        }
    }

    /// Nombre para la pantalla.
    #[must_use]
    pub const fn nombre(self) -> &'static str {
        match self {
            Self::Cancha => "Cancha",
            Self::Camiseta => "Camiseta",
            Self::Botin => "Botín",
            Self::Partido => "Partido",
        }
    }

    /// Entidad de una tabla local.
    #[must_use]
    pub fn desde_tabla(tabla: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|e| e.tabla() == tabla)
    }

    const fn claves(self) -> &'static [Clave] {
        match self {
            Self::Cancha => CLAVES_CANCHA,
            Self::Camiseta => CLAVES_CAMISETA,
            Self::Botin => CLAVES_BOTIN,
            Self::Partido => CLAVES_PARTIDO,
        }
    }

    const fn obligatorias(self) -> &'static [&'static str] {
        match self {
            Self::Partido => &["fecha_hora", "goles", "asistencias"],
            _ => &["nombre"],
        }
    }

    /// Fila "Sin X" que ocupa una FK NOT NULL sin relación (regla 10). No se
    /// sincroniza.
    const fn marcador(self) -> Option<&'static str> {
        match self {
            Self::Cancha => Some("Sin cancha"),
            Self::Camiseta => Some("Sin camiseta"),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ Códecs

fn codigo_de(tabla: &[(i64, &str)], texto: &str) -> Option<i64> {
    tabla.iter().find(|(_, t)| *t == texto).map(|(c, _)| *c)
}

fn texto_de(tabla: &'static [(i64, &'static str)], codigo: i64) -> Option<&'static str> {
    tabla.iter().find(|(c, _)| *c == codigo).map(|(_, t)| *t)
}

/// Códigos de un array de enums (los desconocidos se ignoran).
fn codigos(valor: &Value, tabla: &[(i64, &str)], alias: &[(&str, i64)]) -> Vec<i64> {
    valor
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|texto| {
            codigo_de(tabla, texto).or_else(|| {
                alias
                    .iter()
                    .find(|(nombre, _)| *nombre == texto)
                    .map(|(_, c)| *c)
            })
        })
        .collect()
}

/// "a, b,,c" → "a,b,c".
fn normalizar_tags(texto: &str) -> String {
    texto
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

/// "AAAA-MM-DDTHH:MM" → "AAAA-MM-DD HH:MM:00" (formato de la tabla).
fn fecha_local(texto: &str) -> String {
    let mut fecha = texto.replacen('T', " ", 1);
    if fecha.len() == 16 {
        fecha.push_str(":00");
    }
    fecha
}

/// "AAAA-MM-DD HH:MM:SS" → "AAAA-MM-DDTHH:MM" (sin segundos ni zona).
fn fecha_canonica(texto: &str) -> String {
    texto.get(..16).unwrap_or(texto).replacen(' ', "T", 1)
}

fn es_fecha_hora(texto: &str) -> bool {
    texto.len() == 16
        && texto.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 => b == b':',
            _ => b.is_ascii_digit(),
        })
}

/// 5/7/8/11 a partir de "F5", "Futbol 7", ... (`formato_numero` de C).
fn formato_numero(texto: &str) -> i64 {
    // "11" antes que "1": C probaba "5", "7", "8" y luego "11".
    [("11", 11), ("5", 5), ("7", 7), ("8", 8)]
        .into_iter()
        .find(|(parte, _)| texto.contains(parte))
        .map_or(0, |(_, numero)| numero)
}

/// Id local de un uuid relacionado; sin relación (o pendiente), el marcador
/// "Sin X" si la FK es NOT NULL (se crea solo si `crear`) o `NULL`.
fn relacion_id(
    conn: &Connection,
    tabla: &str,
    marcador: Option<&str>,
    uuid: Option<&str>,
    crear: bool,
) -> Result<SqlValue, DbError> {
    if let Some(uuid) = uuid.filter(|u| !u.is_empty())
        && let Some(id) = conn
            .query_row(
                &format!("SELECT id FROM {tabla} WHERE uuid = ?1"),
                [uuid],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
    {
        return Ok(SqlValue::Integer(id));
    }
    let Some(nombre) = marcador else {
        return Ok(SqlValue::Null);
    };
    if let Some(id) = conn
        .query_row(
            &format!("SELECT id FROM {tabla} WHERE nombre = ?1 ORDER BY id LIMIT 1"),
            [nombre],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(SqlValue::Integer(id));
    }
    if !crear {
        return Ok(SqlValue::Null);
    }
    conn.execute(
        &format!("INSERT INTO {tabla} (nombre, activa) VALUES (?1, 1)"),
        [nombre],
    )?;
    Ok(SqlValue::Integer(conn.last_insert_rowid()))
}

/// Valor local de una clave JSON (parsear).
fn desde_json(
    conn: &Connection,
    codec: Codec,
    valor: &Value,
    crear: bool,
) -> Result<SqlValue, DbError> {
    use SqlValue::{Integer, Null, Real, Text};
    Ok(match codec {
        Codec::Texto => Text(valor.as_str().unwrap_or("").to_string()),
        Codec::Entero(defecto) => Integer(valor.as_i64().unwrap_or(defecto)),
        Codec::EnteroNulo => Integer(valor.as_i64().unwrap_or(-1)),
        Codec::EnteroOpcional => valor.as_i64().map_or(Null, Integer),
        Codec::Real => valor.as_f64().map_or(Null, Real),
        Codec::Bool(defecto) => Integer(i64::from(valor.as_bool().unwrap_or(defecto))),
        Codec::TriEstado => Integer(match valor.as_bool() {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        }),
        Codec::Enum(tabla, defecto) => Integer(
            valor
                .as_str()
                .and_then(|texto| codigo_de(tabla, texto))
                .unwrap_or(defecto),
        ),
        Codec::Formato => Text(
            valor
                .as_str()
                .and_then(|texto| FORMATOS.iter().find(|(_, c)| *c == texto))
                .map_or_else(String::new, |(local, _)| (*local).to_string()),
        ),
        Codec::FechaHora => Text(fecha_local(valor.as_str().unwrap_or(""))),
        Codec::Tags => Text(normalizar_tags(valor.as_str().unwrap_or(""))),
        Codec::Tipos => {
            let tipos: Vec<TipoCancha> = codigos(valor, TIPOS_CANCHA, &[])
                .into_iter()
                .filter_map(|c| TipoCancha::from_i64(c).ok())
                .collect();
            Integer(encode_tipos(&tipos))
        }
        Codec::Superficies => {
            let superficies: Vec<Superficie> = codigos(valor, SUPERFICIES, &[("tierra", 4)])
                .into_iter()
                .filter_map(|c| Superficie::from_i64(c).ok())
                .collect();
            Integer(encode_superficies(&superficies))
        }
        Codec::Relacion(tabla, marcador) => {
            relacion_id(conn, tabla, marcador, valor.as_str(), crear)?
        }
    })
}

/// Valor canónico de una columna local (serializar).
fn a_json(conn: &Connection, codec: Codec, local: &SqlValue) -> Result<Value, DbError> {
    let entero = match local {
        SqlValue::Integer(n) => Some(*n),
        _ => None,
    };
    let texto = match local {
        SqlValue::Text(t) => t.as_str(),
        _ => "",
    };
    Ok(match codec {
        Codec::Texto => json!(texto),
        Codec::Tags => json!(normalizar_tags(texto)),
        Codec::Entero(defecto) => json!(entero.unwrap_or(defecto)),
        Codec::EnteroNulo => entero.filter(|n| *n >= 0).map_or(Value::Null, |n| json!(n)),
        Codec::EnteroOpcional => entero.map_or(Value::Null, |n| json!(n)),
        Codec::Real => match local {
            SqlValue::Real(f) => json!(f),
            SqlValue::Integer(n) => json!(*n as f64),
            _ => Value::Null,
        },
        Codec::Bool(defecto) => json!(entero.map_or(defecto, |n| n != 0)),
        Codec::TriEstado => match entero {
            Some(1) => json!(true),
            Some(2) => json!(false),
            _ => Value::Null,
        },
        Codec::Enum(tabla, _) => entero
            .and_then(|codigo| texto_de(tabla, codigo))
            .map_or(Value::Null, |t| json!(t)),
        Codec::Formato => match formato_numero(texto) {
            0 => Value::Null,
            numero => json!(format!("futbol_{numero}")),
        },
        Codec::FechaHora => json!(fecha_canonica(texto)),
        Codec::Tipos => json!(
            decode_tipos(entero.unwrap_or(0))
                .into_iter()
                .filter_map(|t| texto_de(TIPOS_CANCHA, t.as_i64()))
                .collect::<Vec<_>>()
        ),
        Codec::Superficies => json!(
            decode_superficies(entero.unwrap_or(0))
                .into_iter()
                .filter_map(|s| texto_de(SUPERFICIES, s.as_i64()))
                .collect::<Vec<_>>()
        ),
        Codec::Relacion(tabla, marcador) => {
            let Some(id) = entero else {
                return Ok(Value::Null);
            };
            let fila: Option<(Option<String>, String)> = conn
                .query_row(
                    &format!("SELECT uuid, nombre FROM {tabla} WHERE id = ?1"),
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            match fila {
                Some((Some(uuid), nombre))
                    if !uuid.is_empty() && Some(nombre.as_str()) != marcador =>
                {
                    json!(uuid)
                }
                _ => Value::Null,
            }
        }
    })
}

/// Ajustes para comparar un valor local con uno parseado (regla de no degradar).
fn normalizar(codec: Codec, local: SqlValue) -> SqlValue {
    match (codec, local) {
        (Codec::Tags, SqlValue::Text(t)) => SqlValue::Text(normalizar_tags(&t)),
        (Codec::Real, SqlValue::Integer(n)) => SqlValue::Real(n as f64),
        (_, otro) => otro,
    }
}

/// Faltan claves obligatorias o tienen un tipo inválido (sección 2).
fn valido(entidad: Entidad, payload: &Map<String, Value>) -> bool {
    entidad
        .obligatorias()
        .iter()
        .all(|clave| match (*clave, payload.get(*clave)) {
            ("fecha_hora", Some(Value::String(texto))) => es_fecha_hora(texto),
            ("nombre", Some(Value::String(_))) => true,
            (_, Some(valor)) => valor.as_i64().is_some_and(|n| n >= 0),
            (_, None) => false,
        })
}

// ------------------------------------------------------------- Fila local

/// Fila local con lo que hace falta para serializarla.
#[derive(Debug, Clone, PartialEq)]
struct FilaLocal {
    id: i64,
    actualizado_en: String,
    sync_base: Option<String>,
    sync_payload: Option<Value>,
    /// Un valor por clave de [`Entidad::claves`].
    valores: Vec<SqlValue>,
}

fn leer_fila(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
) -> Result<Option<FilaLocal>, DbError> {
    let tabla = entidad.tabla();
    let lista = entidad
        .claves()
        .iter()
        .map(|(_, columna, _)| {
            if *columna == FAVORITO {
                "COALESCE((SELECT favorito FROM partido_meta m WHERE m.partido_id = partido.id), 0)"
                    .to_string()
            } else {
                format!("\"{columna}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let n = entidad.claves().len();
    Ok(conn
        .query_row(
            &format!(
                "SELECT id, actualizado_en, sync_base, sync_payload, {lista}
                   FROM {tabla} WHERE uuid = ?1"
            ),
            [uuid],
            |row| {
                let payload: Option<String> = row.get(3)?;
                Ok(FilaLocal {
                    id: row.get(0)?,
                    actualizado_en: row.get(1)?,
                    sync_base: row.get(2)?,
                    sync_payload: payload.and_then(|p| serde_json::from_str(&p).ok()),
                    valores: (4..4 + n)
                        .map(|i| row.get::<_, SqlValue>(i))
                        .collect::<rusqlite::Result<_>>()?,
                })
            },
        )
        .optional()?)
}

/// Payload de la fila partiendo del preservado (regla 5).
fn serializar(conn: &Connection, entidad: Entidad, fila: &FilaLocal) -> Result<Value, DbError> {
    let preservado = fila.sync_payload.as_ref().and_then(Value::as_object);
    let mut salida = preservado.cloned().unwrap_or_default();
    for ((clave, _, codec), local) in entidad.claves().iter().zip(&fila.valores) {
        let local = normalizar(*codec, local.clone());
        if let Some(preservado) = preservado {
            let anterior = preservado.get(*clave).unwrap_or(&Value::Null);
            if desde_json(conn, *codec, anterior, false)? == local {
                continue;
            }
        }
        salida.insert((*clave).to_string(), a_json(conn, *codec, &local)?);
    }
    Ok(Value::Object(salida))
}

/// Cuerpo de un registro PB v2 (sin `owner`, que lo agrega quien sube).
fn cuerpo(uuid: &str, deleted: bool, actualizado: &str, payload: Value) -> Value {
    json!({
        "uuid": uuid,
        "deleted": deleted,
        "updated_at_client": actualizado,
        "schema_version": SCHEMA_VERSION,
        "payload": payload,
    })
}

// --------------------------------------------------------------------- Cola

/// Cambio local pendiente de una fila.
struct Pendiente {
    /// Última entrada de la cola considerada.
    hasta_id: i64,
    /// Marca del último cambio (UTC ms Z).
    marca: String,
    /// `sync_base` de la lápida local, si la fila se borró.
    sync_base: Option<String>,
}

fn pendiente(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
) -> Result<Option<Pendiente>, DbError> {
    let fila: (Option<i64>, Option<String>, Option<String>) = conn.query_row(
        "SELECT MAX(id), MAX(creado_en),
                (SELECT sync_base FROM sync_dirty
                  WHERE entidad = ?1 AND uuid = ?2 AND operacion = 'eliminar'
                  ORDER BY id DESC LIMIT 1)
           FROM sync_dirty WHERE entidad = ?1 AND uuid = ?2",
        params![entidad.tabla(), uuid],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(fila.0.map(|hasta_id| Pendiente {
        hasta_id,
        marca: fila.1.unwrap_or_default(),
        sync_base: fila.2,
    }))
}

/// Uuid con cambios pendientes de subir (o con error), en orden de llegada.
pub fn pendientes(conn: &Connection, entidad: Entidad) -> Result<Vec<String>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT uuid FROM sync_dirty
          WHERE entidad = ?1 AND estado IN ('pendiente', 'error')
          GROUP BY uuid ORDER BY MIN(id)",
    )?;
    let uuids = stmt
        .query_map([entidad.tabla()], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(uuids)
}

/// Quita de la cola las entradas del uuid hasta `hasta_id` (las posteriores son
/// cambios hechos mientras se subía).
pub fn marcar_hecho(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
    hasta_id: i64,
) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM sync_dirty WHERE entidad = ?1 AND uuid = ?2 AND id <= ?3",
        params![entidad.tabla(), uuid, hasta_id],
    )?;
    Ok(())
}

/// Marca con error las entradas del uuid.
pub fn marcar_error(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
    error: &str,
) -> Result<(), DbError> {
    conn.execute(
        "UPDATE sync_dirty SET estado = 'error', ultimo_error = ?3
          WHERE entidad = ?1 AND uuid = ?2 AND estado <> 'conflicto'",
        params![entidad.tabla(), uuid, error],
    )?;
    Ok(())
}

fn marcar_conflicto(conn: &Connection, entidad: Entidad, uuid: &str) -> Result<(), DbError> {
    conn.execute(
        "UPDATE sync_dirty SET estado = 'conflicto' WHERE entidad = ?1 AND uuid = ?2",
        params![entidad.tabla(), uuid],
    )?;
    Ok(())
}

/// Filas distintas pendientes de subir.
pub fn contar_pendientes(conn: &Connection) -> Result<i64, DbError> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM (SELECT DISTINCT entidad, uuid FROM sync_dirty
                                WHERE estado IN ('pendiente', 'error'))",
        [],
        |row| row.get(0),
    )?)
}

/// Conflictos sin resolver.
pub fn contar_conflictos(conn: &Connection) -> Result<i64, DbError> {
    Ok(conn.query_row("SELECT COUNT(*) FROM sync_conflicto", [], |row| row.get(0))?)
}

/// Lo que hay que subir de una fila con cambios.
#[derive(Debug, Clone, PartialEq)]
pub struct Subida {
    /// Registro PB v2 sin `owner`.
    pub cuerpo: Value,
    /// Última versión acordada con el servidor.
    pub sync_base: Option<String>,
    /// Última entrada de la cola que cubre.
    pub hasta_id: i64,
    /// No hay nada que subir: el payload es el que ya tiene el servidor (o es
    /// la fila "Sin X").
    pub omitir: bool,
}

/// Registro a subir de una fila local o de su lápida local.
pub fn subida(conn: &Connection, entidad: Entidad, uuid: &str) -> Result<Option<Subida>, DbError> {
    let pendiente = pendiente(conn, entidad, uuid)?;
    let hasta_id = pendiente.as_ref().map_or(0, |p| p.hasta_id);
    match (leer_fila(conn, entidad, uuid)?, pendiente) {
        (Some(fila), pendiente) => {
            let payload = serializar(conn, entidad, &fila)?;
            let actualizado = pendiente
                .map(|p| p.marca)
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| fila.actualizado_en.clone());
            let es_marcador = entidad
                .marcador()
                .is_some_and(|nombre| payload.get("nombre") == Some(&json!(nombre)));
            let sin_cambios =
                fila.sync_base.is_some() && fila.sync_payload.as_ref() == Some(&payload);
            Ok(Some(Subida {
                cuerpo: cuerpo(uuid, false, &actualizado, payload),
                sync_base: fila.sync_base,
                hasta_id,
                omitir: es_marcador || sin_cambios,
            }))
        }
        (None, Some(pendiente)) => Ok(Some(Subida {
            cuerpo: cuerpo(uuid, true, &pendiente.marca, json!({})),
            sync_base: pendiente.sync_base,
            hasta_id,
            omitir: false,
        })),
        (None, None) => Ok(None),
    }
}

/// Registro PB v2 (sin `owner`) que este cliente subiría para el uuid.
pub fn registro_local(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
) -> Result<Option<Value>, DbError> {
    Ok(subida(conn, entidad, uuid)?.map(|s| s.cuerpo))
}

/// El servidor ya tiene la versión `actualizado` con `payload`: pasa a ser la
/// versión acordada y sale de la cola.
pub fn confirmar_subida(
    conn: &mut Connection,
    entidad: Entidad,
    uuid: &str,
    actualizado: &str,
    payload: &Value,
    hasta_id: i64,
) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    modo_remoto(&tx, true)?;
    tx.execute(
        &format!(
            "UPDATE {} SET sync_base = ?1, actualizado_en = ?1, sync_payload = ?2 WHERE uuid = ?3",
            entidad.tabla()
        ),
        params![actualizado, payload.to_string(), uuid],
    )?;
    marcar_hecho(&tx, entidad, uuid, hasta_id)?;
    modo_remoto(&tx, false)?;
    tx.commit()?;
    Ok(())
}

// --------------------------------------------------------------- Conflictos

/// Conflicto entre la versión local y la del servidor.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflicto {
    /// Id de la fila.
    pub id: i64,
    /// Entidad.
    pub entidad: Entidad,
    /// Uuid.
    pub uuid: String,
    /// Registro local (como se subiría).
    pub local: Value,
    /// Registro remoto completo.
    pub remoto: Value,
}

/// Guarda (o reemplaza) el conflicto del uuid y deja su cola en conflicto.
pub fn guardar_conflicto(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
    local: &Value,
    remoto: &Value,
) -> Result<(), DbError> {
    conn.execute(
        "INSERT INTO sync_conflicto (entidad, uuid, local_json, remoto_json, descripcion, creado_en)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now','localtime'))
         ON CONFLICT(uuid) DO UPDATE SET entidad = excluded.entidad,
             local_json = excluded.local_json, remoto_json = excluded.remoto_json,
             descripcion = excluded.descripcion, creado_en = excluded.creado_en",
        params![
            entidad.tabla(),
            uuid,
            local.to_string(),
            remoto.to_string(),
            format!("{} cambió en otro dispositivo.", entidad.nombre())
        ],
    )?;
    marcar_conflicto(conn, entidad, uuid)
}

/// Primer conflicto pendiente.
pub fn primer_conflicto(conn: &Connection) -> Result<Option<Conflicto>, DbError> {
    let fila = conn
        .query_row(
            "SELECT id, entidad, uuid, COALESCE(local_json, '{}'), COALESCE(remoto_json, '{}')
               FROM sync_conflicto ORDER BY id LIMIT 1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    Ok(fila.map(|(id, entidad, uuid, local, remoto)| Conflicto {
        id,
        entidad: Entidad::desde_tabla(&entidad).unwrap_or(Entidad::Partido),
        uuid,
        local: serde_json::from_str(&local).unwrap_or(Value::Null),
        remoto: serde_json::from_str(&remoto).unwrap_or(Value::Null),
    }))
}

/// "Gana lo local": la versión remota pasa a ser la base (marca y payload) y
/// el cambio local queda pendiente con marca de ahora, así la próxima subida
/// pisa al servidor.
pub fn resolver_con_local(conn: &mut Connection, conflicto: &Conflicto) -> Result<(), DbError> {
    let remoto = conflicto.remoto["updated_at_client"].as_str().unwrap_or("");
    let payload = conflicto
        .remoto
        .get("payload")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let tabla = conflicto.entidad.tabla();
    let tx = conn.transaction()?;
    modo_remoto(&tx, true)?;
    tx.execute(
        &format!("UPDATE {tabla} SET sync_base = ?1, sync_payload = ?2 WHERE uuid = ?3"),
        params![remoto, payload.to_string(), conflicto.uuid],
    )?;
    tx.execute(
        "UPDATE sync_dirty SET estado = 'pendiente', ultimo_error = NULL, sync_base = ?3,
                creado_en = ?4
          WHERE entidad = ?1 AND uuid = ?2",
        params![tabla, conflicto.uuid, remoto, ahora_utc()],
    )?;
    tx.execute("DELETE FROM sync_conflicto WHERE id = ?1", [conflicto.id])?;
    modo_remoto(&tx, false)?;
    tx.commit()?;
    Ok(())
}

/// "Gana lo remoto": se aplica el registro del servidor y se descarta el
/// cambio local.
pub fn resolver_con_remoto(conn: &mut Connection, conflicto: &Conflicto) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    modo_remoto(&tx, true)?;
    tx.execute(
        "DELETE FROM sync_dirty WHERE entidad = ?1 AND uuid = ?2",
        params![conflicto.entidad.tabla(), conflicto.uuid],
    )?;
    aplicar_remoto(&tx, conflicto.entidad, &conflicto.remoto, true)?;
    tx.execute("DELETE FROM sync_conflicto WHERE id = ?1", [conflicto.id])?;
    modo_remoto(&tx, false)?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------- Bajada (pull)

/// Qué pasó con un registro remoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Descarga {
    /// Insertado o actualizado.
    Importado,
    /// Borrado (o desactivado si lo usa algún partido).
    Eliminado,
    /// Sin cambios: eco, más viejo que lo local o lápida de algo que no existe.
    Omitido,
    /// Cambió en los dos lados: queda para el usuario.
    Conflicto,
    /// Inválido o con error al aplicarlo: se registra en el log y se saltea.
    Rechazado,
}

/// Aplica una página de registros remotos en una transacción, sin encolar
/// nada, y guarda el cursor (`updated`, `id` del último) en la misma
/// transacción (regla 6).
pub fn aplicar_pagina(
    conn: &mut Connection,
    entidad: Entidad,
    items: &[Value],
) -> Result<Vec<Descarga>, DbError> {
    let mut tx = conn.transaction()?;
    modo_remoto(&tx, true)?;
    let mut resultados = Vec::with_capacity(items.len());
    for item in items {
        let punto = tx.savepoint()?;
        match aplicar_remoto(&punto, entidad, item, false) {
            Ok(descarga) => {
                punto.commit()?;
                resultados.push(descarga);
            }
            Err(error) => {
                drop(punto);
                crate::util::logging::error(&format!(
                    "sync: {} {} no se aplicó: {error}",
                    entidad.coleccion(),
                    item["uuid"]
                ));
                resultados.push(Descarga::Rechazado);
            }
        }
    }
    if let Some(ultimo) = items.last()
        && let (Some(updated), Some(id)) = (ultimo["updated"].as_str(), ultimo["id"].as_str())
    {
        guardar_cursor(&tx, entidad, updated, id)?;
    }
    modo_remoto(&tx, false)?;
    tx.commit()?;
    Ok(resultados)
}

/// Algoritmo `aplicar_remoto` de la sección 5. Con `forzar` (resolver un
/// conflicto a favor del servidor) no mira la cola ni las marcas.
fn aplicar_remoto(
    conn: &Connection,
    entidad: Entidad,
    registro: &Value,
    forzar: bool,
) -> Result<Descarga, DbError> {
    let uuid = registro["uuid"].as_str().unwrap_or("");
    let remoto = registro["updated_at_client"].as_str().unwrap_or("");
    let borrado = registro["deleted"].as_bool() == Some(true);
    let vacio = Map::new();
    let payload = registro["payload"].as_object().unwrap_or(&vacio);
    if uuid.is_empty() || remoto.is_empty() || (!borrado && !valido(entidad, payload)) {
        crate::util::logging::error(&format!(
            "sync: registro inválido en {}: {registro}",
            entidad.coleccion()
        ));
        return Ok(Descarga::Rechazado);
    }
    let tabla = entidad.tabla();
    let local: Option<(i64, String, Option<String>)> = conn
        .query_row(
            &format!("SELECT id, actualizado_en, sync_base FROM {tabla} WHERE uuid = ?1"),
            [uuid],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if !forzar && let Some(pendiente) = pendiente(conn, entidad, uuid)? {
        let base = match &local {
            Some((_, _, base)) => base.clone(),
            None => pendiente.sync_base,
        };
        if base.as_deref() == Some(remoto) {
            // El servidor no cambió desde la última versión acordada.
            return Ok(Descarga::Omitido);
        }
        let local_json =
            registro_local(conn, entidad, uuid)?.unwrap_or_else(|| json!({"uuid": uuid}));
        guardar_conflicto(conn, entidad, uuid, &local_json, registro)?;
        return Ok(Descarga::Conflicto);
    }
    let Some((id, actualizado, _)) = local else {
        if borrado {
            return Ok(Descarga::Omitido);
        }
        let id = escribir(conn, entidad, None, uuid, remoto, payload)?;
        resolver_relaciones(conn, entidad, uuid, id)?;
        return Ok(Descarga::Importado);
    };
    if forzar || remoto > actualizado.as_str() {
        if borrado {
            borrar_o_desactivar(conn, entidad, id, remoto)?;
            return Ok(Descarga::Eliminado);
        }
        escribir(conn, entidad, Some(id), uuid, remoto, payload)?;
        return Ok(Descarga::Importado);
    }
    if remoto == actualizado {
        // Eco de lo que subió este cliente.
        conn.execute(
            &format!("UPDATE {tabla} SET sync_base = ?1 WHERE id = ?2"),
            params![remoto, id],
        )?;
    }
    Ok(Descarga::Omitido)
}

/// Inserta (`id = None`) o actualiza la fila con el payload remoto; devuelve el id.
fn escribir(
    conn: &Connection,
    entidad: Entidad,
    id: Option<i64>,
    uuid: &str,
    remoto: &str,
    payload: &Map<String, Value>,
) -> Result<i64, DbError> {
    let tabla = entidad.tabla();
    let mut columnas: Vec<&str> = Vec::new();
    let mut valores: Vec<SqlValue> = Vec::new();
    let mut favorito = SqlValue::Integer(0);
    for (clave, columna, codec) in entidad.claves() {
        let valor = desde_json(
            conn,
            *codec,
            payload.get(*clave).unwrap_or(&Value::Null),
            true,
        )?;
        if *columna == FAVORITO {
            favorito = valor;
        } else {
            columnas.push(*columna);
            valores.push(valor);
        }
    }
    let valor_de = |columna: &str| -> SqlValue {
        columnas
            .iter()
            .position(|c| *c == columna)
            .map_or(SqlValue::Null, |i| valores[i].clone())
    };
    let tags = match valor_de("tags") {
        SqlValue::Text(t) => t,
        _ => String::new(),
    };
    let codigo = |columna: &str| match valor_de(columna) {
        SqlValue::Integer(n) => n,
        _ => 0,
    };
    let (tipos, superficies) = (codigo("tipo_cancha_codigo"), codigo("superficie_codigo"));
    if entidad == Entidad::Partido {
        let mes = match valor_de("fecha_hora") {
            SqlValue::Text(fecha) => fecha.get(..7).unwrap_or("").to_string(),
            _ => String::new(),
        };
        columnas.push("mes_anio");
        valores.push(SqlValue::Text(mes));
    }
    columnas.extend(["uuid", "sync_base", "sync_payload", "actualizado_en"]);
    valores.extend([
        SqlValue::Text(uuid.to_string()),
        SqlValue::Text(remoto.to_string()),
        SqlValue::Text(Value::Object(payload.clone()).to_string()),
        SqlValue::Text(remoto.to_string()),
    ]);
    let id = if let Some(id) = id {
        valores.push(SqlValue::Integer(id));
        conn.execute(
            &format!(
                "UPDATE {tabla} SET {} WHERE id = ?",
                columnas
                    .iter()
                    .map(|c| format!("\"{c}\" = ?"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            params_from_iter(valores),
        )?;
        id
    } else {
        conn.execute(
            &format!(
                "INSERT INTO {tabla} ({}) VALUES ({})",
                columnas
                    .iter()
                    .map(|c| format!("\"{c}\""))
                    .collect::<Vec<_>>()
                    .join(", "),
                vec!["?"; columnas.len()].join(", ")
            ),
            params_from_iter(valores),
        )?;
        conn.last_insert_rowid()
    };
    match entidad {
        Entidad::Partido => {
            conn.execute("DELETE FROM partido_tag WHERE partido_id = ?1", [id])?;
            for tag in tags.split(',').filter(|t| !t.is_empty()) {
                conn.execute(
                    "INSERT OR IGNORE INTO partido_tag (partido_id, tag) VALUES (?1, ?2)",
                    params![id, tag],
                )?;
            }
            conn.execute(
                "INSERT INTO partido_meta (partido_id, favorito) VALUES (?1, ?2)
                 ON CONFLICT(partido_id) DO UPDATE SET favorito = excluded.favorito",
                params![id, favorito],
            )?;
        }
        Entidad::Cancha => {
            conn.execute("DELETE FROM cancha_tipo WHERE cancha_id = ?1", [id])?;
            conn.execute("DELETE FROM cancha_superficie WHERE cancha_id = ?1", [id])?;
            for tipo in decode_tipos(tipos) {
                conn.execute(
                    "INSERT OR IGNORE INTO cancha_tipo (cancha_id, tipo_codigo) VALUES (?1, ?2)",
                    params![id, tipo.as_i64()],
                )?;
            }
            for superficie in decode_superficies(superficies)
                .into_iter()
                .filter(|s| s.as_i64() > 0)
            {
                conn.execute(
                    "INSERT OR IGNORE INTO cancha_superficie (cancha_id, superficie_codigo) VALUES (?1, ?2)",
                    params![id, superficie.as_i64()],
                )?;
            }
        }
        Entidad::Camiseta | Entidad::Botin => {}
    }
    Ok(id)
}

/// Llegó una entidad nueva: los partidos que la pedían por uuid y quedaron con
/// la relación pendiente ("Sin X" o `NULL`) la toman ahora (regla 10).
fn resolver_relaciones(
    conn: &Connection,
    entidad: Entidad,
    uuid: &str,
    id: i64,
) -> Result<(), DbError> {
    for (clave, columna, codec) in CLAVES_PARTIDO {
        let Codec::Relacion(tabla, marcador) = codec else {
            continue;
        };
        if *tabla != entidad.tabla() {
            continue;
        }
        conn.execute(
            &format!(
                "UPDATE partido SET {columna} = ?1
                  WHERE json_extract(sync_payload, '$.{clave}') = ?2
                    AND ({columna} IS NULL OR {columna} IN (SELECT id FROM {tabla} WHERE nombre = ?3))"
            ),
            params![id, uuid, marcador],
        )?;
    }
    Ok(())
}

/// Lápida ganadora: borra la fila; una cancha, camiseta o botín que usan
/// partidos (FK) se desactiva (regla 9).
fn borrar_o_desactivar(
    conn: &Connection,
    entidad: Entidad,
    id: i64,
    remoto: &str,
) -> Result<(), DbError> {
    if entidad == Entidad::Partido {
        partido_repo::borrar_con_dependencias(conn, id)?;
        return Ok(());
    }
    let tabla = entidad.tabla();
    if let Err(error) = conn.execute(&format!("DELETE FROM {tabla} WHERE id = ?1"), [id]) {
        let error = DbError::from(error);
        if !error.is_foreign_key() {
            return Err(error);
        }
        conn.execute(
            &format!(
                "UPDATE {tabla} SET activa = 0, sync_base = ?1, actualizado_en = ?1,
                        sync_payload = '{{}}' WHERE id = ?2"
            ),
            params![remoto, id],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn columna(db: &Database, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn la_migracion_conserva_las_filas_v1() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        // Base v1: esquema hasta 020 con datos y una lápida.
        let v1 = 20;
        for sql in &super::super::MIGRATIONS[..v1] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", v1 as i64).unwrap();
        conn.execute_batch(
            "INSERT INTO cancha (id, nombre, updated_at) VALUES (1, 'Norte', '2026-03-10 22:00:00');
             INSERT INTO camiseta (id, nombre, uuid) VALUES (1, 'Titular', 'cam-1');
             INSERT INTO botin (id, nombre, uuid) VALUES (1, 'Viejo', 'bot-1');
             INSERT INTO partido (cancha_id, camiseta_id, fecha_hora, goles, uuid, updated_at)
             VALUES (1, 1, '2026-03-10 20:00:00', 2, 'u-1', '2026-03-10 22:00:00');
             INSERT INTO partido (cancha_id, camiseta_id, fecha_hora, goles, uuid)
             VALUES (1, 1, '2026-03-11 20:00:00', 3, 'u-1');
             DELETE FROM botin WHERE id = 1;",
        )
        .unwrap();
        let antes: i64 = conn
            .query_row("SELECT COUNT(*) FROM sync_tombstones", [], |r| r.get(0))
            .unwrap();
        assert_eq!(antes, 1);
        crate::db::migrate(&conn).unwrap();

        let contar = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(contar("SELECT COUNT(*) FROM cancha"), 1);
        assert_eq!(contar("SELECT COUNT(*) FROM camiseta"), 1);
        assert_eq!(contar("SELECT SUM(goles) FROM partido"), 5);
        assert_eq!(
            contar("SELECT COUNT(DISTINCT uuid) FROM partido"),
            2,
            "el uuid repetido se regenera"
        );
        assert_eq!(
            contar("SELECT COUNT(*) FROM cancha WHERE length(uuid) = 36"),
            1
        );
        let (uuid, marca): (String, String) = conn
            .query_row(
                "SELECT uuid, actualizado_en FROM camiseta WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(uuid, "cam-1", "los uuid existentes se conservan");
        assert!(marca.ends_with('Z') && marca.len() == 24, "{marca}");
        let (entidad, operacion): (String, String) = conn
            .query_row(
                "SELECT entidad, operacion FROM sync_dirty WHERE uuid = 'bot-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (entidad.as_str(), operacion.as_str()),
            ("botin", "eliminar")
        );
        assert_eq!(
            contar("SELECT COUNT(*) FROM sqlite_master WHERE name = 'sync_tombstones'"),
            0
        );
    }

    #[test]
    fn los_triggers_encolan_y_preparar_completa_uuid() {
        let mut db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO cancha (id, nombre) VALUES (1, 'C');
                 INSERT INTO camiseta (id, nombre) VALUES (1, 'K');
                 INSERT INTO partido (cancha_id, camiseta_id, fecha_hora) VALUES (1, 1, '2026-01-01 10:00:00');
                 INSERT INTO partido_meta (partido_id, favorito) VALUES (1, 1);",
            )
            .unwrap();
        assert_eq!(
            columna(&db, "SELECT COUNT(*) FROM sync_dirty WHERE uuid IS NULL"),
            4
        );
        preparar(db.conn_mut()).unwrap();
        assert_eq!(contar_pendientes(db.conn()).unwrap(), 3);
        let marca: String = db
            .conn()
            .query_row("SELECT MAX(creado_en) FROM sync_dirty", [], |r| r.get(0))
            .unwrap();
        assert!(marca.ends_with('Z') && marca.len() == 24, "{marca}");
        // Borrar deja la lápida local en la cola.
        db.conn().execute("DELETE FROM partido", []).unwrap();
        let uuid: String = db
            .conn()
            .query_row(
                "SELECT uuid FROM sync_dirty WHERE entidad = 'partido' AND operacion = 'eliminar'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let lapida = registro_local(db.conn(), Entidad::Partido, &uuid)
            .unwrap()
            .unwrap();
        assert_eq!(lapida["deleted"], true);
        assert_eq!(lapida["payload"], json!({}));
    }

    #[test]
    fn codecs_de_enums_y_fechas() {
        assert_eq!(fecha_local("2026-11-22T21:30"), "2026-11-22 21:30:00");
        assert_eq!(fecha_canonica("2026-11-22 21:30:15"), "2026-11-22T21:30");
        assert!(es_fecha_hora("2026-11-22T21:30"));
        assert!(!es_fecha_hora("2026-11-22T21:30:00"));
        assert!(!es_fecha_hora("2026-11-22 21:30"));
        assert_eq!(normalizar_tags(" a, b ,,c"), "a,b,c");
        assert_eq!(formato_numero("F11"), 11);
        let conn = Database::open_in_memory().unwrap();
        let ida = |codec, valor: Value| desde_json(conn.conn(), codec, &valor, false).unwrap();
        assert_eq!(
            ida(Codec::Enum(CLIMA, 0), json!("granizo")),
            SqlValue::Integer(0)
        );
        assert_eq!(
            ida(Codec::Enum(CLIMA, 0), json!(3)),
            SqlValue::Integer(0),
            "sin números v1"
        );
        assert_eq!(
            ida(Codec::Enum(TECHADA, 2), json!("parcial")),
            SqlValue::Integer(2)
        );
        assert_eq!(
            ida(Codec::Superficies, json!(["tierra"])),
            SqlValue::Integer(4)
        );
        assert_eq!(ida(Codec::TriEstado, json!(null)), SqlValue::Integer(0));
        assert_eq!(ida(Codec::EnteroNulo, json!(null)), SqlValue::Integer(-1));
        let vuelta = |codec, valor: SqlValue| a_json(conn.conn(), codec, &valor).unwrap();
        assert_eq!(
            vuelta(Codec::Enum(RESULTADO, 0), SqlValue::Integer(0)),
            Value::Null
        );
        assert_eq!(
            vuelta(Codec::Formato, SqlValue::Text("F7".into())),
            json!("futbol_7")
        );
        assert_eq!(vuelta(Codec::Superficies, SqlValue::Integer(0)), json!([]));
        assert_eq!(
            vuelta(Codec::EnteroNulo, SqlValue::Integer(-1)),
            Value::Null
        );
        // El precio viaja en centavos, sin pasar por pesos.
        assert_eq!(
            vuelta(Codec::Entero(0), SqlValue::Integer(650_050)),
            json!(650_050)
        );
    }
}
