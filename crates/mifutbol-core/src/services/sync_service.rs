//! Sincronización con PocketBase según el contrato v2
//! (`MiFutbolServidor/CONTRATO_SYNC.md`): inicio de sesión y una pasada que
//! primero baja y después sube canchas, camisetas, botines y partidos.
//!
//! - Bajada: cursor por colección sobre (`updated`, `id`) del servidor, guardado
//!   al aplicar cada página. Nunca se filtra por el reloj del cliente.
//! - Subida: GET previo; si el servidor cambió desde `sync_base` queda un
//!   conflicto para que el usuario elija. Si no, PATCH (o POST si no existe).
//! - La contraseña solo viaja al iniciar sesión; se guarda el token, que nunca
//!   se muestra ni se exporta.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::sync_repo::{self, Descarga, Entidad};
use crate::db::{Database, DbError};

/// Registros por página de bajada (regla 6).
const POR_PAGINA: usize = 200;

/// Configuración guardada en `sync_config`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// URL en la red local (Wi-Fi).
    pub url_local: String,
    /// URL remota (HTTPS).
    pub url_remota: String,
    /// Correo de la cuenta.
    pub email: String,
    /// Token de sesión (secreto).
    pub token: String,
    /// Id del usuario en PocketBase.
    pub user_id: String,
    /// Servidor que respondió por última vez.
    pub servidor_activo: String,
    /// Fecha de la última sincronización.
    pub ultima_sync: String,
    /// Sincronizar al iniciar.
    pub auto_sync: bool,
}

impl Config {
    /// Lee la configuración.
    pub fn cargar(conn: &Connection) -> Result<Self, DbError> {
        let leer = |clave| sync_repo::config_get(conn, clave);
        Ok(Self {
            url_local: leer("url_local")?,
            url_remota: leer("url_remota")?,
            email: leer("email")?,
            token: leer("token")?,
            user_id: leer("user_id")?,
            servidor_activo: leer("servidor_activo")?,
            ultima_sync: leer("ultima_sync")?,
            auto_sync: leer("auto_sync")? == "1",
        })
    }

    /// ¿Hay sesión iniciada?
    #[must_use]
    pub fn con_sesion(&self) -> bool {
        !self.token.is_empty() && !self.user_id.is_empty()
    }
}

/// Resumen de una sincronización.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resultado {
    /// Registros subidos.
    pub enviados: u32,
    /// Registros remotos aplicados.
    pub importados: u32,
    /// Borrados remotos aplicados.
    pub eliminados: u32,
    /// Conflictos nuevos.
    pub conflictos: u32,
    /// Registros que fallaron.
    pub errores: u32,
    /// Servidor con el que se completó.
    pub servidor: String,
}

impl Resultado {
    /// Mensaje para la pantalla.
    #[must_use]
    pub fn resumen(&self) -> String {
        format!(
            "Sincronización completada con {}: {} enviados, {} importados, {} eliminados, {} conflictos, {} errores.",
            self.servidor,
            self.enviados,
            self.importados,
            self.eliminados,
            self.conflictos,
            self.errores
        )
    }
}

/// Normaliza una URL: sin espacios, `http://` si no trae esquema y sin barras
/// finales. Solo `http`/`https` (`sync_normalizar_url`).
#[must_use]
pub fn normalizar_url(entrada: &str) -> Option<String> {
    let texto = entrada.trim();
    if texto.is_empty()
        || texto
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\' | '%'))
    {
        return None;
    }
    let mut url = match texto.split_once("://") {
        Some(("http" | "https", resto)) if !resto.is_empty() => texto.to_string(),
        Some(_) => return None,
        None => format!("http://{texto}"),
    };
    while url.len() > 8 && url.ends_with('/') {
        url.pop();
    }
    Some(url)
}

/// Servidores a probar, en orden: el activo, el local y el remoto, sin
/// repetir y como mucho dos (`sync_servidores`).
#[must_use]
pub fn servidores(cfg: &Config) -> Vec<String> {
    let mut lista: Vec<String> = Vec::new();
    for url in [&cfg.servidor_activo, &cfg.url_local, &cfg.url_remota] {
        if let Some(url) = normalizar_url(url)
            && !lista.contains(&url)
            && lista.len() < 2
        {
            lista.push(url);
        }
    }
    lista
}

/// Guarda las URLs (vacío = conservar). Devuelve el error de la que no valga.
pub fn configurar(conn: &Connection, url_local: &str, url_remota: &str) -> Result<(), String> {
    for (clave, valor) in [("url_local", url_local), ("url_remota", url_remota)] {
        if valor.trim().is_empty() {
            continue;
        }
        let url = normalizar_url(valor)
            .ok_or_else(|| format!("URL inválida (usá http:// o https://): {valor}"))?;
        sync_repo::config_set(conn, clave, &url).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Activa o desactiva la sincronización al iniciar. Devuelve el nuevo estado.
pub fn alternar_auto(conn: &Connection) -> Result<bool, DbError> {
    let activo = !Config::cargar(conn)?.auto_sync;
    sync_repo::config_set(conn, "auto_sync", if activo { "1" } else { "0" })?;
    Ok(activo)
}

/// Cierra la sesión: borra token, usuario y cursores.
pub fn cerrar_sesion(conn: &Connection) -> Result<(), DbError> {
    for clave in ["token", "user_id"] {
        sync_repo::config_set(conn, clave, "")?;
    }
    sync_repo::borrar_cursores(conn)
}

// --------------------------------------------------------------------- HTTP

/// Por qué falló una petición (sección 6 del contrato).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Fallo {
    /// Sin respuesta (red, DNS, tiempo agotado), 5xx o error local: corta el sync.
    Red(String),
    /// El servidor rechazó ese registro (4xx que no es de sesión).
    Http(u16, String),
    /// 401: hay que refrescar el token.
    Sesion,
}

impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Red(mensaje) => f.write_str(mensaje),
            Self::Http(status, cuerpo) => f.write_str(&mensaje_http(*status, cuerpo)),
            Self::Sesion => f.write_str("Sesión vencida"),
        }
    }
}

impl From<DbError> for Fallo {
    fn from(error: DbError) -> Self {
        Self::Red(error.to_string())
    }
}

/// Agente con los tiempos de MiFutbolC (5 s conexión, 25 s total). Los códigos
/// HTTP de error se leen como respuesta, no como error.
fn agente() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(25)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Codifica para la query string (todo lo que no sea alfanumérico o `-_.`).
fn codificar(texto: &str) -> String {
    texto
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Hace la petición y devuelve (código, cuerpo). `Err` solo si no hubo respuesta.
fn pedir(
    agente: &ureq::Agent,
    metodo: &str,
    url: &str,
    token: &str,
    cuerpo: Option<&Value>,
) -> Result<(u16, String), String> {
    let respuesta = match metodo {
        "GET" => {
            let mut peticion = agente.get(url).header("Accept", "application/json");
            if !token.is_empty() {
                peticion = peticion.header("Authorization", token);
            }
            peticion.call()
        }
        _ => {
            let mut peticion = if metodo == "PATCH" {
                agente.patch(url)
            } else {
                agente.post(url)
            };
            peticion = peticion.header("Accept", "application/json");
            if !token.is_empty() {
                peticion = peticion.header("Authorization", token);
            }
            match cuerpo {
                Some(cuerpo) => peticion
                    .content_type("application/json")
                    .send(cuerpo.to_string()),
                None => peticion.send_empty(),
            }
        }
    };
    let mut respuesta = respuesta.map_err(|error| format!("Error de red: {error}"))?;
    let status = respuesta.status().as_u16();
    let cuerpo = respuesta.body_mut().read_to_string().unwrap_or_default();
    Ok((status, cuerpo))
}

/// Mensaje del servidor (`message` de PocketBase) o el cuerpo crudo.
fn mensaje_http(status: u16, cuerpo: &str) -> String {
    let mensaje = serde_json::from_str::<Value>(cuerpo)
        .ok()
        .and_then(|json| json["message"].as_str().map(String::from))
        .unwrap_or_else(|| cuerpo.chars().take(200).collect());
    format!("HTTP {status}: {mensaje}")
}

/// Petición que espera JSON 2xx, clasificando el fallo.
fn pedir_json(
    agente: &ureq::Agent,
    metodo: &str,
    url: &str,
    token: &str,
    cuerpo: Option<&Value>,
) -> Result<Value, Fallo> {
    let (status, texto) = pedir(agente, metodo, url, token, cuerpo).map_err(Fallo::Red)?;
    match status {
        200..=299 => Ok(serde_json::from_str(&texto).unwrap_or(Value::Null)),
        401 => Err(Fallo::Sesion),
        500.. => Err(Fallo::Red(mensaje_http(status, &texto))),
        _ => Err(Fallo::Http(status, texto)),
    }
}

/// `auth-with-password` contra un servidor: devuelve (token, id de usuario).
fn autenticar(
    agente: &ureq::Agent,
    base: &str,
    email: &str,
    password: &str,
) -> Result<(String, String), String> {
    let url = format!("{base}/api/collections/users/auth-with-password");
    let cuerpo = json!({"identity": email, "password": password});
    let (status, texto) = pedir(agente, "POST", &url, "", Some(&cuerpo))?;
    match status {
        200..=299 => {}
        400 | 401 => return Err("Correo o contraseña incorrectos".to_string()),
        otro => return Err(format!("El servidor rechazó el inicio de sesión ({otro})")),
    }
    let json: Value = serde_json::from_str(&texto)
        .map_err(|_| "Respuesta de autenticación inválida".to_string())?;
    match (json["token"].as_str(), json["record"]["id"].as_str()) {
        (Some(token), Some(id)) if !token.is_empty() && !id.is_empty() => {
            Ok((token.to_string(), id.to_string()))
        }
        _ => Err("El servidor no devolvió token/usuario".to_string()),
    }
}

/// Inicia sesión probando cada servidor configurado. Guarda token, usuario y
/// servidor activo y reinicia los cursores. La contraseña no se guarda.
pub fn iniciar_sesion(conn: &Connection, email: &str, password: &str) -> Result<String, String> {
    if email.trim().is_empty() || password.is_empty() {
        return Err("Correo y contraseña son obligatorios".to_string());
    }
    let cfg = Config::cargar(conn).map_err(|e| e.to_string())?;
    let lista = servidores(&cfg);
    if lista.is_empty() {
        return Err("Configurá primero la URL del servidor".to_string());
    }
    let agente = agente();
    let mut fallos = Vec::new();
    for servidor in lista {
        match autenticar(&agente, &servidor, email.trim(), password) {
            Ok((token, user_id)) => {
                for (clave, valor) in [
                    ("email", email.trim()),
                    ("token", token.as_str()),
                    ("user_id", user_id.as_str()),
                    ("servidor_activo", servidor.as_str()),
                ] {
                    sync_repo::config_set(conn, clave, valor).map_err(|e| e.to_string())?;
                }
                sync_repo::borrar_cursores(conn).map_err(|e| e.to_string())?;
                return Ok(servidor);
            }
            Err(error) => fallos.push(format!("{servidor}: {error}")),
        }
    }
    Err(format!("No se pudo iniciar sesión. {}", fallos.join("; ")))
}

// ---------------------------------------------------------- Sincronización

/// Estado de una pasada contra un servidor.
struct Pasada<'a> {
    conn: &'a mut Connection,
    agente: &'a ureq::Agent,
    base: String,
    cfg: Config,
    res: &'a mut Resultado,
}

impl Pasada<'_> {
    fn url(&self, entidad: Entidad, resto: &str) -> String {
        format!(
            "{}/api/collections/{}/records{resto}",
            self.base,
            entidad.coleccion()
        )
    }

    /// `auth-refresh` (sección 6): con un token vencido PB no da 401 en los
    /// registros (responde como anónimo), solo acá. 401/403 es sesión vencida;
    /// un 2xx guarda el token nuevo si viene.
    fn refrescar_token(&mut self) -> Result<(), Fallo> {
        let url = format!("{}/api/collections/users/auth-refresh", self.base);
        let json = match pedir_json(self.agente, "POST", &url, &self.cfg.token, None) {
            Err(Fallo::Http(403, _)) => return Err(Fallo::Sesion),
            otro => otro?,
        };
        if let Some(token) = json["token"].as_str().filter(|t| !t.is_empty()) {
            self.cfg.token = token.to_string();
            sync_repo::config_set(self.conn, "token", token)?;
        }
        Ok(())
    }

    /// Registro remoto con ese uuid, si existe.
    fn buscar(&self, entidad: Entidad, uuid: &str) -> Result<Option<Value>, Fallo> {
        let filtro = codificar(&format!("uuid=\"{uuid}\""));
        let url = self.url(entidad, &format!("?filter={filtro}&perPage=1&skipTotal=1"));
        let json = pedir_json(self.agente, "GET", &url, &self.cfg.token, None)?;
        Ok(json["items"].get(0).cloned())
    }

    /// PATCH del registro `id` (sin owner) o POST con owner.
    fn enviar(&self, entidad: Entidad, id: Option<&str>, cuerpo: &Value) -> Result<(), Fallo> {
        let (metodo, url, cuerpo) = match id {
            Some(id) => (
                "PATCH",
                self.url(entidad, &format!("/{}", codificar(id))),
                cuerpo.clone(),
            ),
            None => {
                let mut con_owner = cuerpo.clone();
                con_owner["owner"] = json!(self.cfg.user_id);
                ("POST", self.url(entidad, ""), con_owner)
            }
        };
        pedir_json(self.agente, metodo, &url, &self.cfg.token, Some(&cuerpo)).map(|_| ())
    }

    /// Baja la colección desde su cursor, una página por transacción (regla 6).
    fn bajar(&mut self, entidad: Entidad) -> Result<(), Fallo> {
        loop {
            let (updated, id) = sync_repo::cursor(self.conn, entidad)?;
            let filtro = if updated.is_empty() {
                String::new()
            } else {
                format!(
                    "&filter={}",
                    codificar(&format!(
                        "(updated > \"{updated}\" || (updated = \"{updated}\" && id > \"{id}\"))"
                    ))
                )
            };
            let url = self.url(
                entidad,
                &format!("?page=1&perPage={POR_PAGINA}&skipTotal=1&sort=updated,id{filtro}"),
            );
            let json = pedir_json(self.agente, "GET", &url, &self.cfg.token, None)?;
            let items = json["items"].as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                break;
            }
            for descarga in sync_repo::aplicar_pagina(self.conn, entidad, &items)? {
                match descarga {
                    Descarga::Importado => self.res.importados += 1,
                    Descarga::Eliminado => self.res.eliminados += 1,
                    Descarga::Conflicto => self.res.conflictos += 1,
                    Descarga::Rechazado => self.res.errores += 1,
                    Descarga::Omitido => {}
                }
            }
            // Una página sin `updated`/`id` no mueve el cursor: no hay más que pedir.
            if items.len() < POR_PAGINA || sync_repo::cursor(self.conn, entidad)? == (updated, id) {
                break;
            }
        }
        Ok(())
    }

    /// Sube los pendientes de la entidad. Un registro rechazado queda con error
    /// y no frena a los demás; sin red se corta.
    fn subir(&mut self, entidad: Entidad) -> Result<(), Fallo> {
        for uuid in sync_repo::pendientes(self.conn, entidad)? {
            match self.subir_uno(entidad, &uuid) {
                Ok(()) => {}
                Err(Fallo::Http(status, cuerpo)) => {
                    let mensaje = mensaje_http(status, &cuerpo);
                    sync_repo::marcar_error(self.conn, entidad, &uuid, &mensaje)?;
                    self.res.errores += 1;
                }
                Err(Fallo::Red(error)) => {
                    sync_repo::marcar_error(self.conn, entidad, &uuid, &error)?;
                    self.res.errores += 1;
                    return Err(Fallo::Red(error));
                }
                Err(Fallo::Sesion) => return Err(Fallo::Sesion),
            }
        }
        Ok(())
    }

    /// `subir` de la sección 5 para un uuid.
    fn subir_uno(&mut self, entidad: Entidad, uuid: &str) -> Result<(), Fallo> {
        let Some(subida) = sync_repo::subida(self.conn, entidad, uuid)? else {
            sync_repo::marcar_hecho(self.conn, entidad, uuid, i64::MAX)?;
            return Ok(());
        };
        if subida.omitir {
            sync_repo::marcar_hecho(self.conn, entidad, uuid, subida.hasta_id)?;
            return Ok(());
        }
        let actualizado = subida.cuerpo["updated_at_client"]
            .as_str()
            .unwrap_or("")
            .to_string();
        // Un POST rechazado por uuid repetido se repite una vez, ya con el GET.
        for intento in 0..2 {
            let remoto = self.buscar(entidad, uuid)?;
            if let Some(remoto) = &remoto {
                let marca = remoto["updated_at_client"].as_str().unwrap_or("");
                if marca == actualizado {
                    // Ya estaba subido.
                    sync_repo::confirmar_subida(
                        self.conn,
                        entidad,
                        uuid,
                        &actualizado,
                        &remoto["payload"],
                        subida.hasta_id,
                    )?;
                    return Ok(());
                }
                if Some(marca) != subida.sync_base.as_deref() {
                    // Alguien subió en el medio: no se pisa.
                    sync_repo::guardar_conflicto(self.conn, entidad, uuid, &subida.cuerpo, remoto)?;
                    self.res.conflictos += 1;
                    return Ok(());
                }
            }
            let id = remoto.as_ref().and_then(|r| r["id"].as_str());
            let envio = match self.enviar(entidad, id, &subida.cuerpo) {
                Err(Fallo::Http(404, _)) if id.is_some() => {
                    self.enviar(entidad, None, &subida.cuerpo)
                }
                otro => otro,
            };
            match envio {
                Ok(()) => {
                    sync_repo::confirmar_subida(
                        self.conn,
                        entidad,
                        uuid,
                        &actualizado,
                        &subida.cuerpo["payload"],
                        subida.hasta_id,
                    )?;
                    self.res.enviados += 1;
                    return Ok(());
                }
                Err(Fallo::Http(400, cuerpo))
                    if intento == 0 && cuerpo.contains("validation_not_unique") => {}
                Err(fallo) => return Err(fallo),
            }
        }
        Ok(())
    }

    /// Baja todo y después sube todo, en el orden del contrato (regla 7).
    fn todo(&mut self) -> Result<(), Fallo> {
        // La sesión se renueva antes de tocar cursores o la cola.
        self.refrescar_token()?;
        for entidad in Entidad::TODAS {
            self.fase(|pasada| pasada.bajar(entidad))?;
        }
        for entidad in Entidad::TODAS {
            self.fase(|pasada| pasada.subir(entidad))?;
        }
        sync_repo::config_set(self.conn, "ultima_sync", &sync_repo::ahora_iso())?;
        Ok(())
    }

    /// Una fase; con 401 refresca el token una sola vez y la repite (C podía
    /// reintentar sin fin si el servidor seguía respondiendo 401).
    fn fase(&mut self, correr: impl Fn(&mut Self) -> Result<(), Fallo>) -> Result<(), Fallo> {
        match correr(self) {
            Err(Fallo::Sesion) if self.refrescar_token().is_ok() => correr(self),
            otro => otro,
        }
    }
}

/// Sincroniza (`sync_ejecutar`): por cada servidor, baja y sube las 4
/// colecciones. Si un servidor falla prueba el siguiente.
pub fn ejecutar(conn: &mut Connection) -> Result<Resultado, String> {
    sync_repo::preparar(conn).map_err(|e| e.to_string())?;
    let cfg = Config::cargar(conn).map_err(|e| e.to_string())?;
    if !cfg.con_sesion() {
        return Err("Iniciá sesión de sincronización primero".to_string());
    }
    let lista = servidores(&cfg);
    if lista.is_empty() {
        return Err("Configurá una URL local o remota".to_string());
    }
    let agente = agente();
    let mut resultado = Resultado::default();
    let mut fallos = Vec::new();
    for servidor in lista {
        sync_repo::config_set(conn, "servidor_activo", &servidor).map_err(|e| e.to_string())?;
        let cfg = Config::cargar(conn).map_err(|e| e.to_string())?;
        let mut pasada = Pasada {
            conn: &mut *conn,
            agente: &agente,
            base: servidor.clone(),
            cfg,
            res: &mut resultado,
        };
        match pasada.todo() {
            Ok(()) => {
                resultado.servidor = servidor;
                return Ok(resultado);
            }
            Err(Fallo::Sesion) => {
                return Err("Sesión vencida: volvé a iniciar sesión de sincronización".to_string());
            }
            Err(fallo) => fallos.push(format!("{servidor}: {fallo}")),
        }
    }
    Err(format!(
        "No se pudo sincronizar con ninguna dirección. {}",
        fallos.join("; ")
    ))
}

/// Encola todo y sincroniza ("Subir todo"); lo que no cambió no viaja.
pub fn subir_todos(conn: &mut Connection) -> Result<Resultado, String> {
    sync_repo::preparar(conn).map_err(|e| e.to_string())?;
    sync_repo::encolar_todos(conn).map_err(|e| e.to_string())?;
    ejecutar(conn)
}

/// Resuelve el primer conflicto: conservar la copia local (se vuelve a subir y
/// pisa al servidor) o la del servidor (se aplica y se descarta lo local).
pub fn resolver_conflicto(conn: &mut Connection, conservar_local: bool) -> Result<bool, DbError> {
    let Some(conflicto) = sync_repo::primer_conflicto(conn)? else {
        return Ok(false);
    };
    if conservar_local {
        sync_repo::resolver_con_local(conn, &conflicto)?;
    } else {
        sync_repo::resolver_con_remoto(conn, &conflicto)?;
    }
    Ok(true)
}

/// Datos de la pantalla de estado (sin el token).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Estado {
    /// Configuración (el token solo se usa para saber si hay sesión).
    pub config: Config,
    /// Filas pendientes de subir.
    pub pendientes: i64,
    /// Conflictos sin resolver.
    pub conflictos: i64,
    /// Primer conflicto: (entidad y uuid, local, servidor) en una línea cada uno.
    pub conflicto: Option<(String, String, String)>,
}

/// Una línea con la versión de un registro v2.
fn resumen(entidad: Entidad, registro: &Value) -> String {
    let marca = registro["updated_at_client"].as_str().unwrap_or("-");
    if registro["deleted"] == Value::Bool(true) {
        return format!("borrado · {marca}");
    }
    let payload = &registro["payload"];
    let detalle = match entidad {
        Entidad::Partido => format!(
            "{} · goles {} · asist. {}",
            payload["fecha_hora"].as_str().unwrap_or("-"),
            payload["goles"].as_i64().unwrap_or(0),
            payload["asistencias"].as_i64().unwrap_or(0)
        ),
        _ => payload["nombre"].as_str().unwrap_or("-").to_string(),
    };
    format!("{detalle} · {marca}")
}

/// Estado actual (`sync_menu_estado`).
pub fn estado(conn: &Connection) -> Result<Estado, DbError> {
    Ok(Estado {
        config: Config::cargar(conn)?,
        pendientes: sync_repo::contar_pendientes(conn)?,
        conflictos: sync_repo::contar_conflictos(conn)?,
        conflicto: sync_repo::primer_conflicto(conn)?.map(|c| {
            (
                format!("{} {}", c.entidad.nombre(), c.uuid),
                resumen(c.entidad, &c.local),
                resumen(c.entidad, &c.remoto),
            )
        }),
    })
}

/// Sincronización en un hilo con su propia conexión a la base: la TUI nunca
/// espera la red.
#[derive(Debug, Default)]
pub struct SyncWorker {
    canal: Option<Receiver<Result<Resultado, String>>>,
}

impl SyncWorker {
    /// ¿Hay una sincronización en curso?
    #[must_use]
    pub const fn ocupado(&self) -> bool {
        self.canal.is_some()
    }

    /// Lanza la sincronización sobre la base de `ruta`. `false` si ya había una.
    pub fn lanzar(&mut self, ruta: PathBuf, todos: bool) -> bool {
        if self.canal.is_some() {
            return false;
        }
        let (envio, recepcion) = mpsc::channel();
        std::thread::spawn(move || {
            let resultado = Database::open(&ruta)
                .map_err(|error| error.to_string())
                .and_then(|mut db| {
                    if todos {
                        subir_todos(db.conn_mut())
                    } else {
                        ejecutar(db.conn_mut())
                    }
                });
            let _ = envio.send(resultado);
        });
        self.canal = Some(recepcion);
        true
    }

    /// Resultado listo, sin esperar.
    pub fn recibir(&mut self) -> Option<Result<Resultado, String>> {
        let resultado = match self.canal.as_ref()?.try_recv() {
            Ok(resultado) => resultado,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err("La sincronización terminó sin resultado".to_string())
            }
        };
        self.canal = None;
        Some(resultado)
    }

    /// Espera el resultado (solo tests).
    pub fn esperar(&mut self, limite: Duration) -> Option<Result<Resultado, String>> {
        let resultado = self.canal.as_ref()?.recv_timeout(limite).ok()?;
        self.canal = None;
        Some(resultado)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_urls_como_c() {
        assert_eq!(
            normalizar_url(" 192.168.0.10:8090/ ").as_deref(),
            Some("http://192.168.0.10:8090")
        );
        assert_eq!(
            normalizar_url("https://pb.example.com///").as_deref(),
            Some("https://pb.example.com")
        );
        assert_eq!(normalizar_url("ftp://x"), None);
        assert_eq!(normalizar_url("http://a b"), None);
        assert_eq!(normalizar_url("http://a%20"), None);
        assert_eq!(normalizar_url(""), None);
    }

    #[test]
    fn servidores_sin_repetir_y_como_mucho_dos() {
        let cfg = Config {
            servidor_activo: "http://b".into(),
            url_local: "http://a".into(),
            url_remota: "http://b/".into(),
            ..Config::default()
        };
        assert_eq!(servidores(&cfg), vec!["http://b", "http://a"]);
    }

    #[test]
    fn codifica_el_filtro() {
        assert_eq!(codificar("uuid=\"a-1\""), "uuid%3D%22a-1%22");
    }

    // ------------------------------------------- PocketBase falso (sin red real)

    use crate::db::Database;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// (método, ruta con query, Authorization, cuerpo).
    type Peticion = (String, String, String, String);

    struct Falso {
        base: String,
        peticiones: Arc<Mutex<Vec<Peticion>>>,
    }

    /// Servidor HTTP mínimo en 127.0.0.1:0 que responde con `responder`.
    fn falso(responder: impl Fn(&Peticion) -> (u16, String) + Send + 'static) -> Falso {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let peticiones = Arc::new(Mutex::new(Vec::new()));
        let registro = Arc::clone(&peticiones);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut lector = BufReader::new(stream.try_clone().unwrap());
                let mut linea = String::new();
                if lector.read_line(&mut linea).unwrap_or(0) == 0 {
                    continue;
                }
                let mut partes = linea.split_whitespace();
                let metodo = partes.next().unwrap_or("").to_string();
                let ruta = partes.next().unwrap_or("").to_string();
                let (mut largo, mut auth) = (0, String::new());
                loop {
                    let mut cabecera = String::new();
                    if lector.read_line(&mut cabecera).unwrap_or(0) == 0 || cabecera == "\r\n" {
                        break;
                    }
                    if let Some((nombre, valor)) = cabecera.split_once(':') {
                        match nombre.to_ascii_lowercase().as_str() {
                            "content-length" => largo = valor.trim().parse().unwrap_or(0),
                            "authorization" => auth = valor.trim().to_string(),
                            _ => {}
                        }
                    }
                }
                let mut cuerpo = vec![0; largo];
                let _ = lector.read_exact(&mut cuerpo);
                let peticion = (
                    metodo,
                    ruta,
                    auth,
                    String::from_utf8_lossy(&cuerpo).into_owned(),
                );
                let (status, respuesta) = responder(&peticion);
                registro.lock().unwrap().push(peticion);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{respuesta}",
                    respuesta.len()
                );
            }
        });
        Falso { base, peticiones }
    }

    fn vacio() -> (u16, String) {
        (200, r#"{"items":[],"totalPages":1}"#.to_string())
    }

    /// Base con un partido pendiente (`u-1`) y sesión contra `base`.
    fn base_con_sesion(base: &str) -> Database {
        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO cancha (id, nombre) VALUES (1, 'La Bombonera');
                 INSERT INTO camiseta (id, nombre) VALUES (1, 'Titular');
                 INSERT INTO partido (cancha_id, camiseta_id, fecha_hora, mes_anio, goles, uuid, updated_at)
                 VALUES (1, 1, '2026-03-10 20:00:00', '2026-03', 2, 'u-1', '2026-03-10 22:00:00');",
            )
            .unwrap();
        configurar(db.conn(), base, "").unwrap();
        for (clave, valor) in [("token", "tok"), ("user_id", "usr1")] {
            sync_repo::config_set(db.conn(), clave, valor).unwrap();
        }
        db
    }

    #[test]
    fn login_guarda_el_token_y_nunca_la_contrasena() {
        let pb = falso(|(metodo, ruta, _, _)| {
            if metodo == "POST" && ruta.ends_with("/auth-with-password") {
                (
                    200,
                    r#"{"token":"tok-123","record":{"id":"usr1"}}"#.to_string(),
                )
            } else {
                (404, "{}".to_string())
            }
        });
        let db = Database::open_in_memory().unwrap();
        configurar(db.conn(), &pb.base, "").unwrap();
        assert_eq!(
            iniciar_sesion(db.conn(), " yo@x.com ", "clave-secreta").unwrap(),
            pb.base
        );
        let cfg = Config::cargar(db.conn()).unwrap();
        assert_eq!(
            (cfg.token.as_str(), cfg.user_id.as_str()),
            ("tok-123", "usr1")
        );
        assert_eq!(cfg.email, "yo@x.com");
        assert_eq!(cfg.servidor_activo, pb.base);
        let guardado: String = db
            .conn()
            .query_row(
                "SELECT group_concat(valor, '|') FROM sync_config",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!guardado.contains("clave-secreta"));
        let cuerpo: Value = serde_json::from_str(&pb.peticiones.lock().unwrap()[0].3).unwrap();
        assert_eq!(
            cuerpo,
            json!({"identity": "yo@x.com", "password": "clave-secreta"})
        );
    }

    #[test]
    fn login_rechazado_da_el_mensaje_de_c() {
        let pb = falso(|(_, _, _, cuerpo)| {
            if cuerpo.contains("mala") {
                (400, "{}".into())
            } else {
                (500, "{}".into())
            }
        });
        let db = Database::open_in_memory().unwrap();
        configurar(db.conn(), &pb.base, "").unwrap();
        let error = iniciar_sesion(db.conn(), "yo@x.com", "mala").unwrap_err();
        assert!(error.contains("Correo o contraseña incorrectos"), "{error}");
        let error = iniciar_sesion(db.conn(), "yo@x.com", "otra").unwrap_err();
        assert!(
            error.contains("rechazó el inicio de sesión (500)"),
            "{error}"
        );
        assert!(!Config::cargar(db.conn()).unwrap().con_sesion());
    }

    #[test]
    fn sin_servidor_falla_sin_colgarse() {
        // Puerto que se libera enseguida: conexión rechazada.
        let puerto = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut db = base_con_sesion(&format!("http://127.0.0.1:{puerto}"));
        let error = ejecutar(db.conn_mut()).unwrap_err();
        assert!(error.contains("No se pudo sincronizar"), "{error}");
        assert!(
            !error.contains("tok"),
            "el token no aparece en el error: {error}"
        );
        // Cancha, camiseta y partido siguen en la cola para la próxima.
        assert_eq!(sync_repo::contar_pendientes(db.conn()).unwrap(), 3);
    }

    fn es_lista(ruta: &str, coleccion: &str) -> bool {
        ruta.contains(&format!("/{coleccion}/records?")) && ruta.contains("sort=updated,id")
    }

    #[test]
    fn baja_y_despues_sube_las_cuatro_entidades_en_v2() {
        let pb = falso(|(metodo, ruta, auth, _)| {
            assert_eq!(auth, "tok", "cada petición lleva el token");
            match metodo.as_str() {
                "GET" if es_lista(ruta, "canchas_sync") && !ruta.contains("filter=") => (
                    200,
                    json!({"items": [{
                        "id": "c9", "uuid": "can-remota", "updated": "2026-05-01 10:00:00.000Z",
                        "updated_at_client": "2026-05-01T10:00:00.000Z", "deleted": false,
                        "schema_version": 2, "payload": {"nombre": "Remota", "tipo_cancha": ["futbol_5"]}
                    }]})
                    .to_string(),
                ),
                "GET" => vacio(),
                "POST" => (200, r#"{"id":"nuevo"}"#.to_string()),
                _ => (404, "{}".to_string()),
            }
        });
        let mut db = base_con_sesion(&pb.base);
        let resultado = ejecutar(db.conn_mut()).unwrap();
        assert_eq!(resultado.servidor, pb.base);
        assert_eq!(resultado.errores, 0, "{resultado:?}");
        assert_eq!(resultado.importados, 1, "{resultado:?}");
        assert_eq!(
            resultado.enviados, 3,
            "cancha, camiseta y partido: {resultado:?}"
        );
        let conn = db.conn();
        assert_eq!(sync_repo::contar_pendientes(conn).unwrap(), 0);
        let tipo: i64 = conn
            .query_row(
                "SELECT tipo_cancha_codigo FROM cancha WHERE uuid = 'can-remota'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tipo, 5);
        assert_eq!(
            sync_repo::cursor(conn, Entidad::Cancha).unwrap(),
            ("2026-05-01 10:00:00.000Z".to_string(), "c9".to_string())
        );
        assert!(!Config::cargar(conn).unwrap().ultima_sync.is_empty());

        let peticiones = pb.peticiones.lock().unwrap();
        // Primero se baja todo (en el orden del contrato) y después se sube.
        let listas: Vec<usize> = [
            "canchas_sync",
            "camisetas_sync",
            "botines_sync",
            "partidos_sync",
        ]
        .iter()
        .map(|c| {
            peticiones
                .iter()
                .position(|(_, r, _, _)| es_lista(r, c))
                .unwrap()
        })
        .collect();
        assert!(listas.windows(2).all(|par| par[0] < par[1]), "{listas:?}");
        let primer_post = peticiones
            .iter()
            .position(|(m, r, _, _)| m == "POST" && r.contains("/records"))
            .unwrap();
        assert!(listas.iter().all(|i| *i < primer_post));
        let subida = peticiones
            .iter()
            .find(|(m, r, _, _)| m == "POST" && r.ends_with("/partidos_sync/records"))
            .expect("POST del partido");
        let registro: Value = serde_json::from_str(&subida.3).unwrap();
        let cancha_uuid: String = conn
            .query_row("SELECT uuid FROM cancha WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(registro["uuid"], "u-1");
        assert_eq!(registro["owner"], "usr1");
        assert_eq!(registro["schema_version"], 2);
        assert_eq!(registro["deleted"], false);
        assert_eq!(registro["payload"]["fecha_hora"], "2026-03-10T20:00");
        assert_eq!(registro["payload"]["cancha_uuid"], json!(cancha_uuid));
        assert_eq!(registro["payload"]["tipo_partido"], "amistoso");
        assert!(registro.get("fecha").is_none(), "sin columnas v1");
        assert!(registro["payload"].get("cancha_nombre").is_none());
        let marca = registro["updated_at_client"].as_str().unwrap();
        assert!(marca.ends_with('Z') && marca.len() == 24, "{marca}");
    }

    #[test]
    fn servidor_cambiado_deja_conflicto_y_se_resuelve() {
        let pb = falso(|(metodo, ruta, _, _)| match metodo.as_str() {
            "GET" if ruta.contains("/partidos_sync/records?filter=") => (
                200,
                json!({"items": [{
                    "id": "r1", "uuid": "u-1", "updated_at_client": "2999-01-01T00:00:00.000Z",
                    "deleted": false, "schema_version": 2,
                    "payload": {"fecha_hora": "2026-03-10T20:00", "goles": 7, "asistencias": 3}
                }]})
                .to_string(),
            ),
            "GET" => vacio(),
            _ => (200, r#"{"id":"x"}"#.to_string()),
        });
        let mut db = base_con_sesion(&pb.base);
        let resultado = ejecutar(db.conn_mut()).unwrap();
        assert_eq!(resultado.conflictos, 1, "{resultado:?}");
        let estado = estado(db.conn()).unwrap();
        assert_eq!(estado.conflictos, 1);
        let (titulo, local, servidor) = estado.conflicto.unwrap();
        assert_eq!(titulo, "Partido u-1");
        assert!(
            local.contains("goles 2") && servidor.contains("goles 7"),
            "{local} / {servidor}"
        );
        assert!(
            !pb.peticiones
                .lock()
                .unwrap()
                .iter()
                .any(|(m, r, _, _)| m != "GET" && r.contains("/partidos_sync/")),
            "no pisa la copia del servidor"
        );
        assert!(resolver_conflicto(db.conn_mut(), false).unwrap());
        let goles: i64 = db
            .conn()
            .query_row("SELECT goles FROM partido WHERE uuid = 'u-1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(goles, 7);
        assert_eq!(sync_repo::contar_conflictos(db.conn()).unwrap(), 0);
        assert!(
            sync_repo::pendientes(db.conn(), Entidad::Partido)
                .unwrap()
                .is_empty()
        );
        assert!(!resolver_conflicto(db.conn_mut(), true).unwrap());
    }

    #[test]
    fn rechazo_400_no_frena_y_401_refresca_el_token() {
        let pb = falso(|(metodo, ruta, auth, _)| {
            if ruta.ends_with("/auth-refresh") {
                return (200, r#"{"token":"nuevo"}"#.to_string());
            }
            if auth != "nuevo" {
                return (401, r#"{"message":"expired"}"#.to_string());
            }
            match metodo.as_str() {
                "GET" => vacio(),
                "POST" if ruta.contains("/partidos_sync/") => {
                    (400, r#"{"message":"Failed to create record."}"#.to_string())
                }
                _ => (200, "{}".to_string()),
            }
        });
        let mut db = base_con_sesion(&pb.base);
        let resultado = ejecutar(db.conn_mut()).unwrap();
        assert_eq!(resultado.errores, 1, "{resultado:?}");
        assert_eq!(resultado.enviados, 2, "cancha y camiseta: {resultado:?}");
        assert_eq!(Config::cargar(db.conn()).unwrap().token, "nuevo");
        let (estado, error): (String, String) = db
            .conn()
            .query_row(
                "SELECT estado, ultimo_error FROM sync_dirty WHERE uuid = 'u-1' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(estado, "error");
        assert!(
            error.contains("HTTP 400") && error.contains("Failed to create"),
            "{error}"
        );
    }

    #[test]
    fn la_sync_empieza_con_auth_refresh_y_guarda_el_token_nuevo() {
        let pb = falso(|(metodo, ruta, auth, _)| {
            if ruta.ends_with("/auth-refresh") {
                assert_eq!(auth, "tok");
                return (
                    200,
                    r#"{"token":"tok-2","record":{"id":"usr1"}}"#.to_string(),
                );
            }
            assert_eq!(auth, "tok-2", "{metodo} {ruta}");
            if metodo == "GET" {
                vacio()
            } else {
                (200, r#"{"id":"x"}"#.to_string())
            }
        });
        let mut db = base_con_sesion(&pb.base);
        let resultado = ejecutar(db.conn_mut()).unwrap();
        assert_eq!(resultado.errores, 0, "{resultado:?}");
        assert_eq!(Config::cargar(db.conn()).unwrap().token, "tok-2");
        let peticiones = pb.peticiones.lock().unwrap();
        assert_eq!(peticiones[0].0, "POST");
        assert!(
            peticiones[0]
                .1
                .ends_with("/api/collections/users/auth-refresh")
        );
        assert!(peticiones.len() > 1, "después del refresh sigue la sync");
    }

    #[test]
    fn refresh_rechazado_corta_sin_tocar_registros_cursores_ni_cola() {
        for status in [401_u16, 403] {
            let pb = falso(move |_| (status, r#"{"message":"x","data":{}}"#.to_string()));
            let mut db = base_con_sesion(&pb.base);
            sync_repo::config_set(
                db.conn(),
                "cursor_updated:partidos_sync",
                "2026-01-01 00:00:00.000Z",
            )
            .unwrap();
            sync_repo::config_set(db.conn(), "cursor_id:partidos_sync", "abc").unwrap();
            let pendientes = sync_repo::contar_pendientes(db.conn()).unwrap();
            assert!(pendientes > 0);

            let error = ejecutar(db.conn_mut()).unwrap_err();

            assert!(error.contains("Sesión vencida"), "{status}: {error}");
            let peticiones = pb.peticiones.lock().unwrap();
            assert_eq!(peticiones.len(), 1, "{status}: {peticiones:?}");
            assert!(
                peticiones[0]
                    .1
                    .ends_with("/api/collections/users/auth-refresh")
            );
            assert_eq!(
                sync_repo::cursor(db.conn(), Entidad::Partido).unwrap(),
                ("2026-01-01 00:00:00.000Z".to_string(), "abc".to_string())
            );
            assert_eq!(sync_repo::contar_pendientes(db.conn()).unwrap(), pendientes);
            assert_eq!(Config::cargar(db.conn()).unwrap().token, "tok");
        }
    }

    #[test]
    fn el_hilo_devuelve_el_resultado() {
        let pb = falso(|(metodo, _, _, _)| {
            if metodo == "GET" {
                vacio()
            } else {
                (200, "{}".into())
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("sync.db");
        {
            let db = Database::open(&ruta).unwrap();
            configurar(db.conn(), &pb.base, "").unwrap();
            sync_repo::config_set(db.conn(), "token", "tok").unwrap();
            sync_repo::config_set(db.conn(), "user_id", "usr1").unwrap();
        }
        let mut worker = SyncWorker::default();
        assert!(worker.lanzar(ruta.clone(), false));
        assert!(worker.ocupado());
        assert!(!worker.lanzar(ruta, false), "una sola a la vez");
        let resultado = worker.esperar(Duration::from_secs(20)).unwrap().unwrap();
        assert_eq!(resultado.servidor, pb.base);
        assert!(!worker.ocupado());
    }
}
