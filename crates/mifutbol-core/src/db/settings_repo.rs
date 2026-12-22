//! Repositorio de preferencias (`settings`).

use rusqlite::{Connection, OptionalExtension, params};

use super::error::DbError;
use crate::domain::models::{AppSettings, Language, Mode, TextSize, Theme};

/// Carga las preferencias; si faltan, devuelve los valores por defecto.
pub fn load(conn: &Connection) -> Result<AppSettings, DbError> {
    let settings = conn
        .query_row(
            "SELECT theme, language, mode, text_size, image_viewer, botin_predeterminado,
                    buscar_actualizaciones, acento, copias_dias, reporte_dias
             FROM settings WHERE id = 1",
            [],
            |row| {
                Ok(AppSettings {
                    theme: Theme::try_from(row.get::<_, i64>(0)?).unwrap_or(Theme::Dark),
                    language: Language::try_from(row.get::<_, i64>(1)?)
                        .unwrap_or(Language::Espanol),
                    mode: Mode::try_from(row.get::<_, i64>(2)?).unwrap_or(Mode::Simple),
                    text_size: TextSize::try_from(row.get::<_, i64>(3)?)
                        .unwrap_or(TextSize::Medium),
                    image_viewer: row.get(4)?,
                    botin_predeterminado: row.get(5)?,
                    buscar_actualizaciones: row.get(6)?,
                    acento: row.get(7)?,
                    copias_dias: row.get(8)?,
                    reporte_dias: row.get(9)?,
                })
            },
        )
        .optional()?;
    Ok(settings.unwrap_or_default())
}

/// ¿El tutorial de inicio ya se completó?
pub fn tutorial_completado(conn: &Connection) -> Result<bool, DbError> {
    let valor = conn
        .query_row(
            "SELECT IFNULL(tutorial_completado, 0) FROM settings WHERE id = 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(valor != 0)
}

/// Marca el tutorial como completado.
pub fn marcar_tutorial(conn: &Connection) -> Result<(), DbError> {
    conn.execute(
        "UPDATE settings SET tutorial_completado = 1 WHERE id = 1",
        [],
    )?;
    Ok(())
}

/// Guarda las preferencias (actualiza o crea la fila única).
pub fn save(conn: &Connection, settings: &AppSettings) -> Result<(), DbError> {
    conn.execute(
        "INSERT INTO settings
            (id, theme, language, mode, text_size, image_viewer, botin_predeterminado,
             buscar_actualizaciones, acento, copias_dias, reporte_dias, updated_at)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, datetime('now','localtime'))
         ON CONFLICT (id) DO UPDATE SET
             theme = excluded.theme, language = excluded.language, mode = excluded.mode,
             text_size = excluded.text_size, image_viewer = excluded.image_viewer,
             botin_predeterminado = excluded.botin_predeterminado,
             buscar_actualizaciones = excluded.buscar_actualizaciones,
             acento = excluded.acento, copias_dias = excluded.copias_dias,
             reporte_dias = excluded.reporte_dias, updated_at = excluded.updated_at",
        params![
            settings.theme.as_i64(),
            settings.language.as_i64(),
            settings.mode.as_i64(),
            settings.text_size.as_i64(),
            settings.image_viewer,
            settings.botin_predeterminado,
            settings.buscar_actualizaciones,
            settings.acento,
            settings.copias_dias,
            settings.reporte_dias,
        ],
    )?;
    Ok(())
}

/// Vuelve a las preferencias de fábrica y muestra todos los menús
/// (`reset_settings_to_defaults` de C). Conserva el idioma y lo que otras
/// pantallas eligen: botín predeterminado y visor de imágenes.
pub fn restablecer(conn: &Connection) -> Result<(), DbError> {
    let actuales = load(conn)?;
    save(
        conn,
        &AppSettings {
            language: actuales.language,
            image_viewer: actuales.image_viewer,
            botin_predeterminado: actuales.botin_predeterminado,
            ..AppSettings::default()
        },
    )?;
    conn.execute("UPDATE custom_menus SET enabled = 1", [])?;
    Ok(())
}

/// Muestra u oculta un menú en el modo Personalizado (`set_custom_menu_enabled` de C).
pub fn set_menu_visible(conn: &Connection, clave: &str, visible: bool) -> Result<(), DbError> {
    conn.execute(
        "INSERT OR REPLACE INTO custom_menus (menu_name, enabled) VALUES (?1, ?2)",
        params![clave, i64::from(visible)],
    )?;
    Ok(())
}

/// Claves de `custom_menus` desactivadas. Una clave sin fila cuenta como
/// activa (C la ocultaría): los seeds no traen todas las claves.
#[must_use]
pub fn menus_ocultos(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT menu_name FROM custom_menus WHERE enabled = 0")
        .and_then(|mut stmt| {
            stmt.query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn menus_ocultos_lista_solo_los_desactivados() {
        let db = Database::open_in_memory().unwrap();
        assert!(menus_ocultos(db.conn()).is_empty());
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO custom_menus (menu_name, enabled) VALUES ('logros', 0)",
                [],
            )
            .unwrap();
        assert_eq!(menus_ocultos(db.conn()), vec!["logros".to_string()]);
    }

    #[test]
    fn load_returns_seeded_defaults() {
        let db = Database::open_in_memory().unwrap();
        let settings = load(db.conn()).unwrap();
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.language, Language::Espanol);
    }

    #[test]
    fn save_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = load(db.conn()).unwrap();
        settings.theme = Theme::HighContrast;
        settings.text_size = TextSize::Large;
        settings.buscar_actualizaciones = false;
        (settings.acento, settings.copias_dias, settings.reporte_dias) = (3, 0, 7);
        save(db.conn(), &settings).unwrap();
        assert_eq!(load(db.conn()).unwrap(), settings);
        // Sin fila la crea.
        db.conn().execute("DELETE FROM settings", []).unwrap();
        assert_eq!(load(db.conn()).unwrap(), AppSettings::default());
        save(db.conn(), &settings).unwrap();
        assert_eq!(load(db.conn()).unwrap(), settings);

        settings.language = Language::English;
        save(db.conn(), &settings).unwrap();
        set_menu_visible(db.conn(), "logros", false).unwrap();
        restablecer(db.conn()).unwrap();
        let fabrica = AppSettings {
            language: Language::English,
            ..AppSettings::default()
        };
        assert_eq!(load(db.conn()).unwrap(), fabrica);
        assert!(menus_ocultos(db.conn()).is_empty());
    }
}
