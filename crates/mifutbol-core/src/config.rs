//! Rutas de datos, exportación e importación de MiFutbolGPUI.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::{ProjectDirs, UserDirs};

/// Rutas de la aplicación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// Directorio de datos local.
    pub data_dir: PathBuf,
    /// Base de datos del perfil activo (se abre al iniciar sesión).
    pub db_file: PathBuf,
    /// `users.db` con los perfiles locales (mismo formato que MiFutbolC).
    pub users_file: PathBuf,
    /// Exportaciones.
    pub export_dir: PathBuf,
    /// Importaciones.
    pub import_dir: PathBuf,
    /// Imágenes.
    pub images_dir: PathBuf,
    /// Log de la aplicación.
    pub log_file: PathBuf,
}

impl AppPaths {
    /// Resuelve las rutas del sistema operativo.
    ///
    /// Variables de entorno:
    /// - `MIFUTBOL_HOME`: carpeta única para todos los datos (instalación portátil o pruebas).
    /// - `MIFUTBOL_USERS_DB`: ruta a un `users.db` existente (por ejemplo el de MiFutbolC).
    /// - `MIFUTBOL_DB`: ruta a la base de datos del perfil.
    pub fn discover() -> Result<Self> {
        if let Some(root) = std::env::var_os("MIFUTBOL_HOME").filter(|root| !root.is_empty()) {
            return Ok(Self::with_root(Path::new(&root)));
        }
        let dirs = ProjectDirs::from_path(PathBuf::from("MiFutbolGPUI"))
            .context("No se pudo resolver el directorio de datos")?;
        let data_dir = dirs.data_local_dir().to_path_buf();
        let users_file = std::env::var_os("MIFUTBOL_USERS_DB")
            .map_or_else(|| data_dir.join("users.db"), PathBuf::from);
        let db_file = std::env::var_os("MIFUTBOL_DB")
            .map_or_else(|| data_dir.join("mifutbol.db"), PathBuf::from);
        let documentos = UserDirs::new()
            .and_then(|user| user.document_dir().map(|dir| dir.join("MiFutbolGPUI")))
            .unwrap_or_else(|| data_dir.clone());
        Ok(Self {
            export_dir: documentos.join("Exportaciones"),
            import_dir: documentos.join("Importaciones"),
            images_dir: documentos.join("Imagenes"),
            log_file: data_dir.join("mifutbol-gpui.log"),
            data_dir,
            db_file,
            users_file,
        })
    }

    /// Rutas apoyadas en un directorio temporal (tests y ejecuciones aisladas).
    pub fn with_root(root: &Path) -> Self {
        Self {
            data_dir: root.to_path_buf(),
            db_file: root.join("mifutbol.db"),
            users_file: root.join("users.db"),
            export_dir: root.join("Exportaciones"),
            import_dir: root.join("Importaciones"),
            images_dir: root.join("Imagenes"),
            log_file: root.join("mifutbol-gpui.log"),
        }
    }

    /// Base de los adjuntos `Imagenes/...` guardados en la BD (padre de `images_dir`).
    #[must_use]
    pub fn adjuntos_dir(&self) -> &Path {
        self.images_dir.parent().unwrap_or(&self.data_dir)
    }

    /// Base de datos propia de un perfil: `mifutbol_<usuario>.db`.
    #[must_use]
    pub fn db_usuario(&self, nombre: &str) -> PathBuf {
        self.data_dir
            .join(format!("mifutbol_{}.db", sanitize_filename(nombre)))
    }

    /// Crea los directorios necesarios.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.data_dir,
            &self.export_dir,
            &self.import_dir,
            &self.images_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Sustituye caracteres no válidos para nombres de archivo.
#[must_use]
pub fn sanitize_filename(nombre: &str) -> String {
    nombre
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_root_is_self_consistent() {
        let root = Path::new("C:/tmp/mifutbol-gpui-test");
        let paths = AppPaths::with_root(root);
        assert_eq!(paths.db_file, root.join("mifutbol.db"));
        assert_eq!(paths.users_file, root.join("users.db"));
        assert_eq!(paths.export_dir, root.join("Exportaciones"));
        assert_eq!(paths.adjuntos_dir(), root);
        assert_eq!(paths.db_usuario("Hamer"), root.join("mifutbol_Hamer.db"));
        assert_eq!(paths.db_usuario("a/b:c"), root.join("mifutbol_a_b_c.db"));
    }
}
