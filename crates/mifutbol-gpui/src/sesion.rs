//! Sesión iniciada: base de datos compartida y trabajo en segundo plano.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use mifutbol_core::auth::ProfileStore;
use mifutbol_core::config::AppPaths;
use mifutbol_core::db::Database;

use crate::modulos::{Ctx, EnTexto, Res};

/// Se clona barato para moverla a una tarea de fondo.
#[derive(Clone)]
pub struct Sesion {
    pub db: Arc<Mutex<Database>>,
    pub db_path: PathBuf,
    pub paths: Arc<AppPaths>,
    pub perfil: Arc<str>,
    pub cuentas: Option<ProfileStore>,
}

impl Sesion {
    /// Ejecuta `f` con la conexión compartida. Bloquea: solo desde un hilo de fondo.
    pub fn con<T>(&self, f: impl FnOnce(&mut Ctx) -> Res<T>) -> Res<T> {
        let mut db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut self.ctx(&mut db))
    }

    /// Ejecuta `f` con una conexión propia: el trabajo de red no retiene el
    /// cerrojo y el resto de la aplicación sigue leyendo (WAL).
    pub fn aparte<T>(&self, f: impl FnOnce(&mut Ctx) -> Res<T>) -> Res<T> {
        let mut db = Database::open(&self.db_path).txt()?;
        f(&mut self.ctx(&mut db))
    }

    fn ctx<'a>(&'a self, db: &'a mut Database) -> Ctx<'a> {
        Ctx {
            db,
            paths: &self.paths,
            perfil: &self.perfil,
            cuentas: self.cuentas.as_ref(),
        }
    }
}
