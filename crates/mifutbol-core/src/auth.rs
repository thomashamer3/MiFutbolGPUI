//! Autenticación local de perfiles compatible con `users.db` de MiFutbolC.
//!
//! - Formato nuevo: `pbkdf2-sha256$<iteraciones>$<64 hex>`.
//! - Formato legado: FNV-1a 64 bits en dos pasadas (16 hex).
//! - Un perfil sin hash almacenado no pide contraseña.
//! - La contraseña es una barrera de interfaz: no cifra la base de datos.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use rand::rngs::OsRng;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use thiserror::Error;
use zeroize::Zeroizing;

/// Iteraciones actuales de PBKDF2-HMAC-SHA256.
pub const PBKDF2_ITERATIONS: u32 = 600_000;
/// Límite máximo aceptado al leer un hash almacenado.
pub const PBKDF2_MAX_ITERATIONS: u32 = 10_000_000;
/// Longitud de la sal en bytes (se almacena como 32 caracteres hex).
pub const SALT_LEN: usize = 16;
/// Longitud de la clave derivada en bytes.
pub const DIGEST_LEN: usize = 32;
/// Máximo de caracteres del nombre de usuario.
pub const MAX_USERNAME_CHARS: usize = 64;

const FORMAT_PREFIX: &str = "pbkdf2-sha256$";

/// Errores del almacén de perfiles.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("El nombre de usuario es obligatorio")]
    EmptyUsername,
    #[error("El nombre de usuario es demasiado largo (máximo 64 caracteres)")]
    UsernameTooLong,
    #[error("El nombre de usuario contiene caracteres no válidos")]
    InvalidUsername,
    #[error("Ya existe un perfil con ese nombre")]
    UserExists,
    #[error("Usuario o contraseña incorrectos")]
    InvalidCredentials,
    #[error("Error en la base de datos de perfiles: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("No se pudo preparar el directorio de perfiles: {0}")]
    Io(#[from] std::io::Error),
}

/// Resultado de comprobar una contraseña contra un hash almacenado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordVerification {
    /// Contraseña correcta y hash actualizado.
    Valid,
    /// Contraseña correcta pero el hash debe migrarse (legado o pocas iteraciones).
    ValidNeedsRehash,
    /// Contraseña incorrecta o hash corrupto.
    Invalid,
}

/// Perfil autenticado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub username: String,
    /// `true` si el perfil tiene contraseña almacenada.
    pub requires_password: bool,
}

/// Almacén de perfiles locales sobre `users.db`.
///
/// Es clonable y seguro de compartir: cada operación abre su propia conexión,
/// de modo que el login puede ejecutarse en un hilo de fondo sin compartir
/// `rusqlite::Connection` entre hilos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    /// Abre (o crea) el `users.db` y garantiza la tabla `local_users`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AuthError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let store = Self { path };
        store.ensure_schema()?;
        Ok(store)
    }

    /// Ruta del archivo `users.db`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(&self) -> Result<Connection, AuthError> {
        let conn = Connection::open(&self.path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(conn)
    }

    fn ensure_schema(&self) -> Result<(), AuthError> {
        let conn = self.connect()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS local_users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                password_salt TEXT DEFAULT '',
                password_hash TEXT DEFAULT '',
                created_at TEXT DEFAULT CURRENT_TIMESTAMP
            );",
        )?;
        Ok(())
    }

    /// Lista los nombres de perfil existentes.
    pub fn list_profiles(&self) -> Result<Vec<String>, AuthError> {
        let conn = self.connect()?;
        let mut stmt =
            conn.prepare("SELECT username FROM local_users ORDER BY username COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut users = Vec::new();
        for row in rows {
            users.push(row?);
        }
        Ok(users)
    }

    /// Crea un perfil nuevo. Una contraseña vacía crea un perfil sin contraseña.
    pub fn create_profile(&self, username: &str, password: &str) -> Result<Profile, AuthError> {
        let username = self.nombre_libre(username)?;
        let (salt, hash) = credenciales(password);
        self.insertar(username, &salt, &hash)
    }

    /// Agrega un perfil con la sal y el hash de otro `users.db`: MiFutbolC usa
    /// el mismo formato, así que la contraseña sigue siendo la misma.
    pub fn import_profile(
        &self,
        username: &str,
        salt: &str,
        hash: &str,
    ) -> Result<Profile, AuthError> {
        self.insertar(self.nombre_libre(username)?, salt, hash)
    }

    fn nombre_libre<'a>(&self, username: &'a str) -> Result<&'a str, AuthError> {
        let username = normalize_username(username)?;
        // Windows no distingue mayúsculas en los archivos: «ana» abriría los datos de «Ana».
        let buscado = username.to_lowercase();
        if self
            .list_profiles()?
            .iter()
            .any(|perfil| perfil.to_lowercase() == buscado)
        {
            return Err(AuthError::UserExists);
        }
        Ok(username)
    }

    fn insertar(&self, username: &str, salt: &str, hash: &str) -> Result<Profile, AuthError> {
        self.connect()?.execute(
            "INSERT INTO local_users (username, password_salt, password_hash) VALUES (?1, ?2, ?3)",
            params![username, salt, hash],
        )?;
        Ok(Profile {
            username: username.to_string(),
            requires_password: !hash.is_empty(),
        })
    }

    /// Cambia la contraseña tras comprobar la actual. Una nueva vacía la quita.
    pub fn change_password(
        &self,
        username: &str,
        current: &str,
        new: &str,
    ) -> Result<(), AuthError> {
        let profile = self.authenticate(username, current)?;
        let (salt, hash) = credenciales(new);
        self.connect()?.execute(
            "UPDATE local_users SET password_salt = ?1, password_hash = ?2 WHERE username = ?3",
            params![salt, hash, profile.username],
        )?;
        Ok(())
    }

    /// Quita el perfil de `users.db` tras comprobar su contraseña.
    /// La base de datos del perfil no se toca.
    pub fn delete_profile(&self, username: &str, password: &str) -> Result<(), AuthError> {
        let profile = self.authenticate(username, password)?;
        self.connect()?.execute(
            "DELETE FROM local_users WHERE username = ?1",
            params![profile.username],
        )?;
        Ok(())
    }

    /// Autentica un perfil. Migra a PBKDF2 los hashes legados o débiles.
    ///
    /// Un perfil sin contraseña acepta cualquier entrada (la interfaz puede
    /// omitir el campo). Si la migración del hash falla, el login sigue siendo
    /// válido y se reintentará en el próximo inicio de sesión.
    pub fn authenticate(&self, username: &str, password: &str) -> Result<Profile, AuthError> {
        let username = normalize_username(username)?;
        let conn = self.connect()?;
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT password_salt, password_hash FROM local_users WHERE username = ?1",
                params![username],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((salt, stored_hash)) = row else {
            return Err(AuthError::InvalidCredentials);
        };
        if stored_hash.is_empty() {
            return Ok(Profile {
                username: username.to_string(),
                requires_password: false,
            });
        }
        let verification = verify_stored_password(password, &salt, &stored_hash);
        match verification {
            PasswordVerification::Invalid => Err(AuthError::InvalidCredentials),
            PasswordVerification::Valid => Ok(Profile {
                username: username.to_string(),
                requires_password: true,
            }),
            PasswordVerification::ValidNeedsRehash => {
                let (new_salt, new_hash) = (generate_salt_hex(), String::new());
                let new_hash = if new_hash.is_empty() {
                    build_password_hash(password, &new_salt)
                } else {
                    new_hash
                };
                let _ = conn.execute(
                    "UPDATE local_users SET password_salt = ?1, password_hash = ?2 WHERE username = ?3",
                    params![new_salt, new_hash, username],
                );
                Ok(Profile {
                    username: username.to_string(),
                    requires_password: true,
                })
            }
        }
    }
}

/// Sal y hash a guardar; vacíos si el perfil queda sin contraseña.
fn credenciales(password: &str) -> (String, String) {
    if password.is_empty() {
        return (String::new(), String::new());
    }
    let salt = generate_salt_hex();
    let hash = build_password_hash(password, &salt);
    (salt, hash)
}

fn normalize_username(username: &str) -> Result<&str, AuthError> {
    let trimmed = username.trim();
    if trimmed.is_empty() {
        return Err(AuthError::EmptyUsername);
    }
    if trimmed.chars().count() > MAX_USERNAME_CHARS {
        return Err(AuthError::UsernameTooLong);
    }
    if trimmed.chars().any(|c| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        return Err(AuthError::InvalidUsername);
    }
    Ok(trimmed)
}

/// Genera una sal aleatoria de 16 bytes codificada en 32 caracteres hex.
#[must_use]
pub fn generate_salt_hex() -> String {
    let mut bytes = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut bytes);
    hex_encode(&bytes)
}

/// Construye el hash almacenado con el formato actual.
#[must_use]
pub fn build_password_hash(password: &str, salt_hex: &str) -> String {
    let derived = derive_pbkdf2(password, salt_hex, PBKDF2_ITERATIONS);
    format!(
        "{FORMAT_PREFIX}{PBKDF2_ITERATIONS}${}",
        hex_encode(&derived[..])
    )
}

/// Deriva la clave PBKDF2-HMAC-SHA256 (32 bytes). La sal se usa como texto hex ASCII,
/// igual que en MiFutbolC.
#[must_use]
pub fn derive_pbkdf2(
    password: &str,
    salt_hex: &str,
    iterations: u32,
) -> Zeroizing<[u8; DIGEST_LEN]> {
    let mut derived = Zeroizing::new([0u8; DIGEST_LEN]);
    pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        salt_hex.as_bytes(),
        iterations,
        &mut derived[..],
    );
    derived
}

/// Hash legado de MiFutbolC: FNV-1a 64 bits en dos pasadas.
#[must_use]
pub fn legacy_fnv1a_hash(password: &str, salt_hex: &str) -> String {
    let first = format!("{salt_hex}:{password}");
    let h1 = fnv1a64(first.as_bytes());
    let second = format!("{password}:{h1:016x}:{salt_hex}");
    let h2 = fnv1a64(second.as_bytes());
    format!("{h2:016x}")
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Verifica una contraseña contra el par (sal, hash) almacenado en `local_users`.
#[must_use]
pub fn verify_stored_password(
    password: &str,
    salt_hex: &str,
    stored_hash: &str,
) -> PasswordVerification {
    if let Some(rest) = stored_hash.strip_prefix(FORMAT_PREFIX) {
        let Some((iterations_text, digest_hex)) = rest.split_once('$') else {
            return PasswordVerification::Invalid;
        };
        let Ok(iterations) = iterations_text.parse::<u32>() else {
            return PasswordVerification::Invalid;
        };
        if iterations == 0 || iterations > PBKDF2_MAX_ITERATIONS {
            return PasswordVerification::Invalid;
        }
        let Some(stored) = hex_decode_digest(digest_hex) else {
            return PasswordVerification::Invalid;
        };
        let derived = derive_pbkdf2(password, salt_hex, iterations);
        let matches: bool = derived[..].ct_eq(&stored[..]).into();
        if !matches {
            return PasswordVerification::Invalid;
        }
        return if iterations < PBKDF2_ITERATIONS {
            PasswordVerification::ValidNeedsRehash
        } else {
            PasswordVerification::Valid
        };
    }
    let calculated = legacy_fnv1a_hash(password, salt_hex);
    if constant_time_str_eq(&calculated, stored_hash) {
        PasswordVerification::ValidNeedsRehash
    } else {
        PasswordVerification::Invalid
    }
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    a.ct_eq(b).into()
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn hex_decode_digest(text: &str) -> Option<[u8; DIGEST_LEN]> {
    let bytes = text.as_bytes();
    if bytes.len() != DIGEST_LEN * 2 {
        return None;
    }
    let mut out = [0u8; DIGEST_LEN];
    for (i, chunk) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const SALT: &str = "00112233445566778899aabbccddeeff";

    #[test]
    fn pbkdf2_matches_mifutbolc_vector() {
        let hash = build_password_hash("Clave123", SALT);
        assert_eq!(
            hash,
            "pbkdf2-sha256$600000$86a7cf024ef0fe1f078ec6aa32eb2023962df97e8d6f6bf387e3bd24a3614687"
        );
        assert_eq!(
            verify_stored_password("Clave123", SALT, &hash),
            PasswordVerification::Valid
        );
        assert_eq!(
            verify_stored_password("otra", SALT, &hash),
            PasswordVerification::Invalid
        );
    }

    #[test]
    fn legacy_fnv_matches_mifutbolc_vector_and_requests_rehash() {
        assert_eq!(legacy_fnv1a_hash("Clave123", SALT), "5ba679873c1b95b4");
        assert_eq!(
            verify_stored_password("Clave123", SALT, "5ba679873c1b95b4"),
            PasswordVerification::ValidNeedsRehash
        );
        assert_eq!(
            verify_stored_password("mala", SALT, "5ba679873c1b95b4"),
            PasswordVerification::Invalid
        );
    }

    #[test]
    fn weak_iteration_count_requests_rehash() {
        let derived = derive_pbkdf2("secreto", SALT, 1_000);
        let stored = format!("pbkdf2-sha256$1000${}", hex_encode(&derived[..]));
        assert_eq!(
            verify_stored_password("secreto", SALT, &stored),
            PasswordVerification::ValidNeedsRehash
        );
    }

    #[test]
    fn malformed_hashes_are_rejected() {
        for bad in [
            "pbkdf2-sha256$",
            "pbkdf2-sha256$600000$abc",
            "pbkdf2-sha256$0$0000000000000000000000000000000000000000000000000000000000000000",
            "pbkdf2-sha256$99999999$0000000000000000000000000000000000000000000000000000000000000000",
            "otro-formato",
        ] {
            assert_eq!(
                verify_stored_password("x", SALT, bad),
                PasswordVerification::Invalid,
                "{bad}"
            );
        }
    }

    #[test]
    fn store_create_list_and_authenticate() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(dir.path().join("users.db")).unwrap();
        let profile = store.create_profile("Hamer", "Clave123").unwrap();
        assert!(profile.requires_password);
        store.create_profile("Invitado", "").unwrap();
        assert_eq!(store.list_profiles().unwrap(), vec!["Hamer", "Invitado"]);
        // En Windows «hamer» abriría el mismo archivo de datos que «Hamer».
        for repetido in ["Hamer", "hamer"] {
            assert!(matches!(
                store.create_profile(repetido, "x"),
                Err(AuthError::UserExists)
            ));
        }
        let ok = store.authenticate("Hamer", "Clave123").unwrap();
        assert_eq!(ok.username, "Hamer");
        assert!(matches!(
            store.authenticate("Hamer", "incorrecta"),
            Err(AuthError::InvalidCredentials)
        ));
        assert!(matches!(
            store.authenticate("Nadie", "x"),
            Err(AuthError::InvalidCredentials)
        ));
        assert!(
            !store
                .authenticate("Invitado", "")
                .unwrap()
                .requires_password
        );
        assert!(matches!(
            store.create_profile("  ", "x"),
            Err(AuthError::EmptyUsername)
        ));
        assert!(matches!(
            store.create_profile("a/b", "x"),
            Err(AuthError::InvalidUsername)
        ));
    }

    #[test]
    fn authenticate_migrates_legacy_hash_to_pbkdf2() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("users.db");
        let store = ProfileStore::open(&path).unwrap();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "INSERT INTO local_users (username, password_salt, password_hash) VALUES (?1, ?2, ?3)",
                params!["Legacy", SALT, "5ba679873c1b95b4"],
            )
            .unwrap();
        }
        store.authenticate("Legacy", "Clave123").unwrap();
        let conn = Connection::open(&path).unwrap();
        let (salt, hash): (String, String) = conn
            .query_row(
                "SELECT password_salt, password_hash FROM local_users WHERE username = 'Legacy'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_ne!(salt, SALT);
        assert!(hash.starts_with("pbkdf2-sha256$600000$"));
        assert!(
            store
                .authenticate("Legacy", "Clave123")
                .unwrap()
                .requires_password
        );
    }

    #[test]
    fn change_and_delete_require_the_current_password() {
        let dir = tempdir().unwrap();
        let store = ProfileStore::open(dir.path().join("users.db")).unwrap();
        store.create_profile("Ana", "vieja").unwrap();
        store.create_profile("Beto", "").unwrap();

        assert!(matches!(
            store.change_password("Ana", "mala", "nueva"),
            Err(AuthError::InvalidCredentials)
        ));
        store.change_password("Ana", "vieja", "nueva").unwrap();
        assert!(store.authenticate("Ana", "vieja").is_err());
        assert!(store.authenticate("Ana", "nueva").is_ok());
        assert!(matches!(
            store.delete_profile("Ana", "vieja"),
            Err(AuthError::InvalidCredentials)
        ));
        store.change_password("Ana", "nueva", "").unwrap();
        assert!(!store.authenticate("Ana", "").unwrap().requires_password);

        store.delete_profile("Ana", "").unwrap();
        assert_eq!(store.list_profiles().unwrap(), ["Beto"]);
    }

    #[test]
    fn salt_is_random_hex_of_16_bytes() {
        let a = generate_salt_hex();
        let b = generate_salt_hex();
        assert_eq!(a.len(), SALT_LEN * 2);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    }
}
