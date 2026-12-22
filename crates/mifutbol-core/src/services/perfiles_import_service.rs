//! Importación de los perfiles de MiFutbolC: `users.db` (tabla `local_users`)
//! más un `mifutbol_<usuario>.db` por perfil en el mismo directorio.
//!
//! Cada perfil conserva su nombre y su contraseña y recibe su propia base. Los
//! archivos de MiFutbolC se abren en solo lectura.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::auth::ProfileStore;
use crate::config::AppPaths;
use crate::db::Database;
use crate::services::legacy_import_service::{self, ImportError};

/// Resultado de la importación de perfiles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumenPerfiles {
    /// Perfiles creados y filas copiadas de su base (0 si no tenía).
    pub perfiles: Vec<(String, usize)>,
    /// Perfiles omitidos o importados con problemas.
    pub advertencias: Vec<String>,
}

/// Directorio de datos de MiFutbolC (`%LOCALAPPDATA%\MiFutbolC\data` o `./data`).
#[must_use]
pub fn directorio_c_por_defecto() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(|base| PathBuf::from(base).join("MiFutbolC").join("data"))
    } else {
        Some(PathBuf::from("./data"))
    }
}

/// Nombre, sal y hash de cada perfil de `data_dir_c` que todavía no está en `store`.
fn pendientes(
    store: &ProfileStore,
    data_dir_c: &Path,
) -> Result<Vec<(String, String, String)>, ImportError> {
    let users = data_dir_c.join("users.db");
    if !users.is_file() {
        return Err(ImportError::NoExiste(users.display().to_string()));
    }
    let locales: Vec<String> = store
        .list_profiles()
        .map_err(|error| ImportError::Io(error.to_string()))?
        .iter()
        .map(|nombre| nombre.to_lowercase())
        .collect();
    let origen = Connection::open_with_flags(&users, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut usuarios: Vec<(String, String, String)> = origen
        .prepare(
            "SELECT username, COALESCE(password_salt, ''), COALESCE(password_hash, '')
               FROM local_users ORDER BY id",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    usuarios.retain(|(nombre, ..)| !locales.contains(&nombre.trim().to_lowercase()));
    Ok(usuarios)
}

/// ¿MiFutbolC tiene en este equipo perfiles que todavía no están en `store`?
#[must_use]
pub fn hay_pendientes(store: &ProfileStore, data_dir_c: &Path) -> bool {
    pendientes(store, data_dir_c).is_ok_and(|perfiles| !perfiles.is_empty())
}

/// Importa los perfiles de `data_dir_c` que faltan. Un perfil con problemas no
/// detiene a los demás: queda en `advertencias`.
pub fn importar_perfiles(
    store: &ProfileStore,
    paths: &AppPaths,
    data_dir_c: &Path,
) -> Result<ResumenPerfiles, ImportError> {
    let mut resumen = ResumenPerfiles::default();
    for (nombre, salt, hash) in pendientes(store, data_dir_c)? {
        let destino = paths.db_usuario(nombre.trim());
        if destino.exists() {
            // Son los datos de un perfil eliminado de la lista: mezclarlos los arruinaría.
            resumen.advertencias.push(format!(
                "{nombre}: omitido, ya existe su archivo de datos ({})",
                destino.display()
            ));
            continue;
        }
        let perfil = match store.import_profile(&nombre, &salt, &hash) {
            Ok(perfil) => perfil.username,
            Err(error) => {
                resumen
                    .advertencias
                    .push(format!("{nombre}: omitido ({error})"));
                continue;
            }
        };
        let datos = data_dir_c.join(format!("mifutbol_{nombre}.db"));
        let mut filas = 0;
        if datos.is_file() {
            match importar_datos(&destino, &datos, &paths.images_dir) {
                Ok(importado) => {
                    filas = importado.total();
                    resumen.advertencias.extend(
                        importado
                            .advertencias
                            .into_iter()
                            .map(|aviso| format!("{nombre}: {aviso}")),
                    );
                }
                Err(error) => resumen
                    .advertencias
                    .push(format!("{nombre}: perfil creado sin datos ({error})")),
            }
        }
        resumen.perfiles.push((perfil, filas));
    }
    Ok(resumen)
}

fn importar_datos(
    destino: &Path,
    origen: &Path,
    imagenes: &Path,
) -> Result<legacy_import_service::ImportResumen, ImportError> {
    let mut db = Database::open(destino).map_err(|error| ImportError::Io(error.to_string()))?;
    let mut resumen = legacy_import_service::importar(db.conn_mut(), origen)?;
    // Los datos ya entraron: si fallan las imágenes se avisa sin perder el resto.
    if let Err(error) = legacy_import_service::copiar_imagenes(origen, imagenes) {
        resumen.advertencias.push(error.to_string());
    }
    resumen.advertencias.extend(
        legacy_import_service::imagenes_ausentes(db.conn(), imagenes)?
            .into_iter()
            .map(|ruta| format!("no se encontró la imagen {ruta}")),
    );
    Ok(resumen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importa_solo_los_perfiles_que_faltan_con_su_clave_y_sus_datos() {
        let raiz = tempfile::tempdir().unwrap();
        let origen = raiz.path().join("c");
        let c = ProfileStore::open(origen.join("users.db")).unwrap();
        for (nombre, clave) in [("Ana", "secreta"), ("Beto", ""), ("Hamer", "")] {
            c.create_profile(nombre, clave).unwrap();
        }
        Connection::open(origen.join("mifutbol_Ana.db"))
            .unwrap()
            .execute_batch(
                "CREATE TABLE camiseta (id INTEGER PRIMARY KEY, nombre TEXT);
                 CREATE TABLE partido (id INTEGER PRIMARY KEY);
                 INSERT INTO camiseta VALUES (1, 'Titular');",
            )
            .unwrap();

        let paths = AppPaths::with_root(&raiz.path().join("gpui"));
        let store = ProfileStore::open(&paths.users_file).unwrap();
        store.create_profile("hamer", "").unwrap();
        // Un archivo de datos sin perfil no se pisa.
        std::fs::write(paths.db_usuario("Beto"), b"datos de antes").unwrap();

        assert!(hay_pendientes(&store, &origen));
        let resumen = importar_perfiles(&store, &paths, &origen).unwrap();
        assert_eq!(resumen.perfiles, [("Ana".to_string(), 1)]);
        assert_eq!(resumen.advertencias.len(), 1, "{:?}", resumen.advertencias);
        assert!(resumen.advertencias[0].starts_with("Beto: omitido"));
        assert_eq!(store.list_profiles().unwrap(), ["Ana", "hamer"]);
        assert!(store.authenticate("Ana", "otra").is_err());
        assert!(store.authenticate("Ana", "secreta").is_ok());
        assert_eq!(
            std::fs::read(paths.db_usuario("Beto")).unwrap(),
            b"datos de antes"
        );

        assert!(!hay_pendientes(&store, raiz.path()));
        assert!(importar_perfiles(&store, &paths, raiz.path()).is_err());
    }
}
