//! Controladores de los módulos.
//!
//! Cada módulo traduce `mifutbol-core` a datos de pantalla (tabla, filtros,
//! ficha, formulario y acciones). No dibuja nada ni conoce la ventana:
//! [`crate::vista::Vista`] lo ejecuta en segundo plano y pinta el resultado.
//!
//! Los textos fijos se escriben en español y `crate::textos` busca su inglés.

mod ajustes;
mod analitica;
mod bienestar;
mod carrera;
mod equipamiento;
mod equipos;
mod finanzas;
mod gestion;
mod partidos;
mod personal;
#[cfg(test)]
mod pruebas;
mod sistema;
mod torneos;

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::SharedString;
use mifutbol_core::auth::ProfileStore;
use mifutbol_core::config::{AppPaths, sanitize_filename};
use mifutbol_core::db::Database;
use mifutbol_core::domain::calendario::CalendarioState;
use mifutbol_core::domain::dates::{Date, DateTime};
use mifutbol_core::domain::reporte::Reporte;
use mifutbol_core::domain::{Cents, Module, dates, validation};
use mifutbol_core::services::export_service;
use mifutbol_core::util::text::normalize;
use zeroize::Zeroize;

/// Resultado con el error ya listo para mostrar.
pub type Res<T> = Result<T, String>;

/// Convierte cualquier error del núcleo en texto para la interfaz.
pub trait EnTexto<T> {
    fn txt(self) -> Res<T>;
}

impl<T, E: Display> EnTexto<T> for Result<T, E> {
    fn txt(self) -> Res<T> {
        self.map_err(|error| error.to_string())
    }
}

/// Lo que un controlador puede usar mientras corre en segundo plano.
pub struct Ctx<'a> {
    pub db: &'a mut Database,
    pub paths: &'a AppPaths,
    pub perfil: &'a str,
    pub cuentas: Option<&'a ProfileStore>,
}

/// Pestaña, búsqueda y filtros elegidos por el usuario.
#[derive(Debug, Clone, Default)]
pub struct Consulta {
    pub pestana: usize,
    pub texto: String,
    pub filtros: Vec<(&'static str, String)>,
}

impl Consulta {
    pub fn filtro(&self, clave: &str) -> &str {
        self.filtros
            .iter()
            .find(|(nombre, _)| *nombre == clave)
            .map_or("", |(_, valor)| valor)
    }

    pub fn id(&self, clave: &str) -> Option<i64> {
        self.filtro(clave).parse().ok()
    }

    pub fn fijar(&mut self, clave: &'static str, valor: String) {
        match self.filtros.iter_mut().find(|(nombre, _)| *nombre == clave) {
            Some((_, actual)) => *actual = valor,
            None => self.filtros.push((clave, valor)),
        }
    }
}

/// Celda de tabla: el texto visible y, si existe, su clave numérica de orden.
#[derive(Debug, Clone, PartialEq)]
pub struct Celda {
    pub texto: SharedString,
    pub orden: Option<f64>,
}

impl Celda {
    pub fn con_orden(texto: impl Into<SharedString>, orden: impl Into<f64>) -> Self {
        Self {
            texto: texto.into(),
            orden: Some(orden.into()),
        }
    }
}

impl From<String> for Celda {
    fn from(texto: String) -> Self {
        Self {
            texto: texto.into(),
            orden: None,
        }
    }
}

impl From<&str> for Celda {
    fn from(texto: &str) -> Self {
        texto.to_string().into()
    }
}

#[allow(clippy::cast_precision_loss)]
impl From<i64> for Celda {
    fn from(valor: i64) -> Self {
        Self::con_orden(valor.to_string(), valor as f64)
    }
}

impl From<f64> for Celda {
    fn from(valor: f64) -> Self {
        Self::con_orden(format!("{valor:.2}"), valor)
    }
}

#[allow(clippy::cast_precision_loss)]
impl From<Cents> for Celda {
    fn from(valor: Cents) -> Self {
        Self::con_orden(valor.display_ars(), valor.0 as f64)
    }
}

impl From<bool> for Celda {
    fn from(valor: bool) -> Self {
        Self::con_orden(if valor { "✓" } else { "" }, u8::from(valor))
    }
}

/// Fechas: `DD/MM/AAAA` a la vista y días desde una época fija para ordenar.
#[allow(clippy::cast_precision_loss)]
pub fn celda_fecha(fecha: Date) -> Celda {
    let base = dates::fecha(2000, 1, 1).unwrap_or(fecha);
    Celda::con_orden(
        dates::display_date(fecha),
        dates::dias_entre(base, fecha) as f64,
    )
}

#[allow(clippy::cast_precision_loss)]
pub fn celda_fecha_hora(momento: DateTime) -> Celda {
    let base = dates::fecha(2000, 1, 1).unwrap_or_else(|| momento.date());
    let dias = dates::dias_entre(base, momento.date()) as f64;
    let minutos = f64::from(momento.hour()) * 60.0 + f64::from(momento.minute());
    Celda::con_orden(dates::display_datetime(momento), dias + minutos / 1440.0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fila {
    pub id: i64,
    pub celdas: Vec<Celda>,
}

/// Construye una fila a partir de valores heterogéneos.
macro_rules! fila {
    ($id:expr; $($celda:expr),+ $(,)?) => {
        $crate::modulos::Fila {
            id: $id,
            celdas: vec![$($crate::modulos::Celda::from($celda)),+],
        }
    };
}
pub(crate) use fila;

#[derive(Debug, Clone, Copy)]
pub struct Col {
    pub titulo: &'static str,
    pub ancho: f32,
    pub numero: bool,
    /// Los valores son etiquetas del dominio y se traducen al mostrarlos.
    pub traducir: bool,
}

pub const fn col(titulo: &'static str, ancho: f32) -> Col {
    Col {
        titulo,
        ancho,
        numero: false,
        traducir: false,
    }
}

impl Col {
    pub const fn num(mut self) -> Self {
        self.numero = true;
        self
    }

    pub const fn tr(mut self) -> Self {
        self.traducir = true;
        self
    }
}

/// Bloque de una ficha, un informe o una estadística.
#[derive(Debug, Clone, PartialEq)]
pub enum Bloque {
    Titulo(String),
    Texto(String),
    Dato(&'static str, String),
    /// Barras comparadas con la mayor del grupo.
    Barras(Vec<(String, f64)>),
    /// Barras sobre un máximo conocido, como una nota de 0 a 10.
    Escala(Vec<(String, f64)>, f64),
    Linea(Vec<(String, f64)>),
    Imagen(PathBuf),
}

pub fn titulo(texto: impl Into<String>) -> Bloque {
    Bloque::Titulo(texto.into())
}

pub fn texto(contenido: impl Into<String>) -> Bloque {
    Bloque::Texto(contenido.into())
}

pub fn dato(etiqueta: &'static str, valor: impl Display) -> Bloque {
    Bloque::Dato(etiqueta, valor.to_string())
}

/// Convierte un informe del núcleo en bloques.
#[allow(clippy::cast_precision_loss)]
pub fn informe(reporte: Reporte) -> Vec<Bloque> {
    let mut bloques = vec![titulo(reporte.titulo)];
    for linea in reporte.lineas {
        if let Some(seccion) = linea.strip_prefix("== ") {
            bloques.push(titulo(seccion));
        } else if !linea.is_empty() {
            bloques.push(texto(linea));
        }
    }
    if !reporte.barras.is_empty() {
        bloques.push(Bloque::Barras(
            reporte
                .barras
                .into_iter()
                .map(|(clave, valor)| (clave, valor as f64))
                .collect(),
        ));
    }
    bloques
}

/// Opciones `(valor, etiqueta)` de un selector.
pub type Opciones = Vec<(String, String)>;

pub fn opciones<V: ToString, E: ToString>(lista: impl IntoIterator<Item = (V, E)>) -> Opciones {
    lista
        .into_iter()
        .map(|(valor, etiqueta)| (valor.to_string(), etiqueta.to_string()))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Filtro {
    pub clave: &'static str,
    pub etiqueta: &'static str,
    pub opciones: Opciones,
    pub valor: String,
}

/// Filtro con la opción "Todos" y el valor actual de la consulta.
pub fn filtro(
    q: &Consulta,
    clave: &'static str,
    etiqueta: &'static str,
    lista: Opciones,
) -> Filtro {
    let mut todas = vec![(String::new(), "Todos".to_string())];
    todas.extend(lista);
    Filtro {
        clave,
        etiqueta,
        opciones: todas,
        valor: q.filtro(clave).to_string(),
    }
}

/// Filtro obligatorio: sin elección usa la primera opción.
pub fn selector(
    q: &Consulta,
    clave: &'static str,
    etiqueta: &'static str,
    lista: Opciones,
) -> Filtro {
    let actual = q.filtro(clave);
    let valor = if lista.iter().any(|(valor, _)| valor == actual) {
        actual.to_string()
    } else {
        lista.first().map_or_else(String::new, |(v, _)| v.clone())
    };
    Filtro {
        clave,
        etiqueta,
        opciones: lista,
        valor,
    }
}

/// Qué pide una acción antes de ejecutarse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pide {
    Nada,
    Formulario,
    Archivo,
}

#[derive(Debug, Clone, Copy)]
pub struct Accion {
    pub clave: &'static str,
    pub etiqueta: &'static str,
    /// Necesita una fila seleccionada.
    pub fila: bool,
    pub pide: Pide,
    /// Pregunta de confirmación.
    pub confirmar: Option<&'static str>,
    /// Usa la red: corre con su propia conexión para no bloquear al resto.
    pub red: bool,
}

pub const fn accion(clave: &'static str, etiqueta: &'static str) -> Accion {
    Accion {
        clave,
        etiqueta,
        fila: false,
        pide: Pide::Nada,
        confirmar: None,
        red: false,
    }
}

impl Accion {
    pub const fn fila(mut self) -> Self {
        self.fila = true;
        self
    }

    pub const fn form(mut self) -> Self {
        self.pide = Pide::Formulario;
        self
    }

    pub const fn archivo(mut self) -> Self {
        self.pide = Pide::Archivo;
        self
    }

    pub const fn confirmar(mut self, pregunta: &'static str) -> Self {
        self.confirmar = Some(pregunta);
        self
    }

    pub const fn red(mut self) -> Self {
        self.red = true;
        self
    }
}

pub const CREAR: Accion = accion("crear", "Nuevo").form();
pub const EDITAR: Accion = accion("editar", "Editar").fila().form();
pub const ELIMINAR: Accion = accion("eliminar", "Eliminar")
    .fila()
    .confirmar("¿Eliminar el registro seleccionado?");

/// Todo lo que una pestaña muestra.
#[derive(Debug, Clone, Default)]
pub struct Contenido {
    pub columnas: Vec<Col>,
    pub filas: Vec<Fila>,
    pub tarjetas: Vec<(&'static str, String)>,
    pub bloques: Vec<Bloque>,
    pub acciones: Vec<Accion>,
    pub filtros: Vec<Filtro>,
    pub buscable: bool,
    /// La fila seleccionada tiene ficha (`Modulo::detalle`).
    pub ficha: bool,
    pub calendario: Option<CalendarioState>,
}

/// Pestaña que solo muestra un informe.
pub fn solo_bloques(bloques: Vec<Bloque>) -> Contenido {
    Contenido {
        bloques,
        ..Contenido::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tipo {
    Texto,
    Largo,
    Clave,
    Si,
    Opcion(Opciones),
    Multi(Opciones),
    Archivo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Campo {
    pub clave: &'static str,
    pub etiqueta: &'static str,
    pub tipo: Tipo,
    pub valor: String,
    pub ayuda: SharedString,
    /// Encabezado que se dibuja antes del campo.
    pub seccion: &'static str,
    /// Solo se muestra si otro campo tiene alguno de estos valores.
    pub solo_si: Option<(&'static str, &'static [&'static str])>,
}

pub fn campo(clave: &'static str, etiqueta: &'static str, valor: impl ToString) -> Campo {
    Campo {
        clave,
        etiqueta,
        tipo: Tipo::Texto,
        valor: valor.to_string(),
        ayuda: SharedString::default(),
        seccion: "",
        solo_si: None,
    }
}

impl Campo {
    pub fn tipo(mut self, tipo: Tipo) -> Self {
        self.tipo = tipo;
        self
    }

    pub fn largo(self) -> Self {
        self.tipo(Tipo::Largo)
    }

    pub fn clave(self) -> Self {
        self.tipo(Tipo::Clave)
    }

    pub fn archivo(self) -> Self {
        self.tipo(Tipo::Archivo)
    }

    pub fn opcion(self, lista: Opciones) -> Self {
        self.tipo(Tipo::Opcion(lista))
    }

    /// Selector de 1 a 10.
    pub fn escala(self) -> Self {
        self.opcion(opciones((1..=10).map(|n| (n, n))))
    }

    pub fn ayuda(mut self, ayuda: impl Into<SharedString>) -> Self {
        self.ayuda = ayuda.into();
        self
    }

    pub fn seccion(mut self, nombre: &'static str) -> Self {
        self.seccion = nombre;
        self
    }

    pub fn solo_si(mut self, clave: &'static str, valores: &'static [&'static str]) -> Self {
        self.solo_si = Some((clave, valores));
        self
    }
}

/// Campo sí/no.
pub fn casilla(clave: &'static str, etiqueta: &'static str, valor: bool) -> Campo {
    campo(clave, etiqueta, if valor { "1" } else { "0" }).tipo(Tipo::Si)
}

/// Importe editable: vacío si es cero.
pub fn importe(clave: &'static str, etiqueta: &'static str, valor: Cents) -> Campo {
    let texto = if valor.is_zero() {
        String::new()
    } else {
        format!("{},{:02}", valor.units(), valor.remainder().abs())
    };
    campo(clave, etiqueta, texto).ayuda("Ejemplo: 1500,50")
}

pub fn opcional<T: ToString>(valor: Option<T>) -> String {
    valor.map_or_else(String::new, |valor| valor.to_string())
}

/// Valores enviados por un formulario. Se borran de memoria al soltarse,
/// porque algunos son contraseñas.
#[derive(Default)]
pub struct Valores(pub Vec<(&'static str, String)>);

impl Drop for Valores {
    fn drop(&mut self) {
        for (_, valor) in &mut self.0 {
            valor.zeroize();
        }
    }
}

impl Valores {
    /// Texto sin espacios alrededor; vacío si el campo no se mostró.
    pub fn txt(&self, clave: &str) -> &str {
        self.crudo(clave).trim()
    }

    /// Valor tal como se escribió (contraseñas).
    pub fn crudo(&self, clave: &str) -> &str {
        self.0
            .iter()
            .find(|(nombre, _)| *nombre == clave)
            .map_or("", |(_, valor)| valor)
    }

    pub fn s(&self, clave: &str) -> String {
        self.txt(clave).to_string()
    }

    pub fn si(&self, clave: &str) -> bool {
        self.txt(clave) == "1"
    }

    /// Entero; vacío vale cero.
    pub fn int(&self, clave: &str) -> Res<i64> {
        Ok(self.int_opc(clave)?.unwrap_or(0))
    }

    pub fn int_opc(&self, clave: &str) -> Res<Option<i64>> {
        match self.txt(clave) {
            "" => Ok(None),
            valor => valor
                .parse()
                .map(Some)
                .map_err(|_| format!("{}: «{valor}» no es un número entero", legible(clave))),
        }
    }

    pub fn dec_opc(&self, clave: &str) -> Res<Option<f64>> {
        match self.txt(clave) {
            "" => Ok(None),
            valor => valor
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|numero| numero.is_finite())
                .map(Some)
                .ok_or_else(|| format!("{}: «{valor}» no es un número", legible(clave))),
        }
    }

    /// Importe; vacío vale cero.
    pub fn plata(&self, clave: &'static str) -> Res<Cents> {
        match self.txt(clave) {
            "" => Ok(Cents::ZERO),
            valor => validation::money(valor, clave).txt(),
        }
    }

    pub fn fecha(&self, clave: &'static str) -> Res<Date> {
        validation::date(self.txt(clave), clave).txt()
    }

    pub fn fecha_hora(&self, clave: &'static str) -> Res<DateTime> {
        validation::datetime(self.txt(clave), clave).txt()
    }

    /// Código de enum del núcleo (`Tipo::from_i64`).
    pub fn codigo<T, E: Display>(
        &self,
        clave: &str,
        convertir: impl Fn(i64) -> Result<T, E>,
    ) -> Res<T> {
        convertir(self.int(clave)?).txt()
    }

    /// Códigos de un campo múltiple.
    pub fn lista(&self, clave: &str) -> impl Iterator<Item = i64> + '_ {
        self.txt(clave)
            .split(',')
            .filter_map(|valor| valor.trim().parse().ok())
    }
}

fn legible(clave: &str) -> String {
    clave.replace('_', " ")
}

/// Cambios que afectan a la sesión completa, no solo a la pantalla.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Alcance {
    #[default]
    Pantalla,
    /// Releer ajustes y menús ocultos.
    Ajustes,
    CerrarSesion,
}

/// Resultado de una acción.
#[derive(Debug, Clone, Default)]
pub struct Efecto {
    pub mensaje: String,
    pub bloques: Vec<Bloque>,
    /// Archivo a abrir con el programa del sistema.
    pub abrir: Option<PathBuf>,
    pub url: Option<String>,
    pub alcance: Alcance,
    /// Módulo y registro a mostrar a continuación.
    pub ir: Option<(Module, i64)>,
    /// Filtros que la acción deja elegidos.
    pub filtros: Vec<(&'static str, String)>,
}

impl Efecto {
    pub fn filtro(mut self, clave: &'static str, valor: impl ToString) -> Self {
        self.filtros.push((clave, valor.to_string()));
        self
    }

    pub fn bloques(mut self, bloques: Vec<Bloque>) -> Self {
        self.bloques = bloques;
        self
    }

    pub fn abrir(mut self, ruta: PathBuf) -> Self {
        self.abrir = Some(ruta);
        self
    }

    pub const fn alcance(mut self, alcance: Alcance) -> Self {
        self.alcance = alcance;
        self
    }
}

pub fn hecho(mensaje: impl Into<String>) -> Res<Efecto> {
    Ok(efecto(mensaje))
}

pub fn efecto(mensaje: impl Into<String>) -> Efecto {
    Efecto {
        mensaje: mensaje.into(),
        ..Efecto::default()
    }
}

/// Efecto con un dato variable aparte, para que el mensaje se pueda traducir.
pub fn hecho_con(
    mensaje: &'static str,
    etiqueta: &'static str,
    valor: impl Display,
) -> Res<Efecto> {
    Ok(efecto(mensaje).bloques(vec![dato(etiqueta, valor)]))
}

/// Abre una URL guardada por el usuario solo si es `http(s)`.
pub fn abrir_url(url: &str) -> Res<Efecto> {
    let url = url.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(Efecto {
            url: Some(url.to_string()),
            ..Efecto::default()
        })
    } else {
        Err("El registro no tiene un enlace http(s) válido".to_string())
    }
}

pub fn exige(id: Option<i64>) -> Res<i64> {
    id.ok_or_else(|| "Selecciona una fila".to_string())
}

pub fn no_disponible<T>() -> Res<T> {
    Err("Acción no disponible".to_string())
}

/// Copia una imagen elegida a `Imagenes/` y devuelve la ruta a guardar.
/// Una ruta que ya apunta a la carpeta (o vacía) queda como está.
pub fn guardar_imagen(cx: &Ctx, prefijo: &str, ruta: &str) -> Res<String> {
    validation::image_path(ruta).txt()?;
    let origen = Path::new(ruta);
    if ruta.is_empty()
        || resolver_imagen(cx.paths, ruta).is_some_and(|r| r.starts_with(&cx.paths.images_dir))
    {
        return Ok(ruta.to_string());
    }
    if !origen.is_file() {
        return Err(format!("No existe la imagen: {ruta}"));
    }
    let extension = origen
        .extension()
        .map_or_else(|| "png".to_string(), |e| e.to_string_lossy().to_lowercase());
    let nombre = format!(
        "{prefijo}_{}.{extension}",
        dates::ahora_fmt("%Y%m%d_%H%M%S_%3f")
    );
    std::fs::create_dir_all(&cx.paths.images_dir).txt()?;
    std::fs::copy(origen, cx.paths.images_dir.join(&nombre))
        .map_err(|error| format!("No se pudo copiar la imagen: {error}"))?;
    Ok(format!("Imagenes/{nombre}"))
}

/// Ruta real de una imagen guardada, si el archivo existe.
pub fn resolver_imagen(paths: &AppPaths, ruta: &str) -> Option<PathBuf> {
    if ruta.trim().is_empty() {
        return None;
    }
    let original = Path::new(ruta.trim());
    [
        original.to_path_buf(),
        paths.adjuntos_dir().join(original),
        paths.images_dir.join(original.file_name()?),
    ]
    .into_iter()
    .find(|candidato| candidato.is_absolute() && candidato.is_file())
}

pub fn bloque_imagen(cx: &Ctx, ruta: &str) -> Option<Bloque> {
    resolver_imagen(cx.paths, ruta).map(Bloque::Imagen)
}

/// Segundos desde 1970, para lo que se hace una vez cada tanto.
pub fn epoca() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|t| i64::try_from(t.as_secs()).ok())
        .unwrap_or(0)
}

/// Exporta el listado visible. La pantalla la ofrece en toda tabla con filas.
pub const EXPORTAR: Accion = accion("exportar", "Exportar listado");

/// Escribe el listado filtrado en CSV, JSON, HTML y Markdown.
pub fn exportar_listado(
    modulo: &dyn Modulo,
    cx: &mut Ctx,
    q: &Consulta,
    nombre: &str,
) -> Res<Efecto> {
    let contenido = modulo.cargar(cx, q)?;
    let cabeceras: Vec<&str> = contenido.columnas.iter().map(|c| c.titulo).collect();
    let filas: Vec<Vec<String>> = contenido
        .filas
        .iter()
        .map(|fila| fila.celdas.iter().map(|c| c.texto.to_string()).collect())
        .collect();
    let entidad = sanitize_filename(&normalize(nombre)).replace(' ', "_");
    let rutas =
        export_service::exportar(&cx.paths.export_dir, &entidad, &cabeceras, &filas).txt()?;
    Ok(efecto("Exportación lista").bloques(
        rutas
            .iter()
            .map(|ruta| dato("Archivo", ruta.display()))
            .collect(),
    ))
}

pub trait Modulo: Send + Sync {
    /// Pestañas del módulo; una sola pestaña no se dibuja.
    fn pestanas(&self) -> &'static [&'static str] {
        &[""]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido>;

    fn detalle(&self, _cx: &mut Ctx, _q: &Consulta, _id: i64) -> Res<Vec<Bloque>> {
        Ok(Vec::new())
    }

    fn formulario(
        &self,
        _cx: &mut Ctx,
        _q: &Consulta,
        _accion: &str,
        _id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        no_disponible()
    }

    fn ejecutar(
        &self,
        _cx: &mut Ctx,
        _q: &Consulta,
        _accion: &str,
        _id: Option<i64>,
        _v: &Valores,
    ) -> Res<Efecto> {
        no_disponible()
    }
}

/// Controlador de cada módulo del menú.
pub fn de(modulo: Module) -> &'static dyn Modulo {
    match modulo {
        Module::Calendario => &gestion::Calendario,
        Module::Camisetas => &equipamiento::Camisetas,
        Module::Canchas => &equipamiento::Canchas,
        Module::Botines => &equipamiento::Botines,
        Module::Equipos => &equipos::Equipos,
        Module::Partidos => &partidos::Partidos,
        Module::Lesiones => &gestion::Lesiones,
        Module::Estadisticas => &analitica::Estadisticas,
        Module::Logros => &analitica::Logros,
        Module::Financiamiento => &finanzas::Finanzas,
        Module::Torneos => &torneos::Torneos,
        Module::Temporadas => &torneos::Temporadas,
        Module::Analisis => &analitica::Analisis,
        Module::Bienestar => &bienestar::Bienestar,
        Module::Carrera => &carrera::Carrera,
        Module::Recordatorios => &gestion::Recordatorios,
        Module::Colecciones => &personal::Colecciones,
        Module::Records => &analitica::Records,
        Module::Tiendas => &personal::Tiendas,
        Module::Media => &personal::Media,
        Module::Tutorial => &sistema::Tutorial,
        Module::Resumen => &personal::Resumen,
        Module::Amigos => &personal::Amigos,
        Module::Ajustes => &ajustes::Datos,
        Module::Sincronizacion => &sistema::Sincronizacion,
        Module::Progresion => &carrera::Progresion,
        Module::EntrenadorIa => &analitica::Entrenador,
        Module::Usuario => &sistema::Usuario,
    }
}

/// Pantallas que no son un módulo del menú.
pub fn notificaciones() -> &'static dyn Modulo {
    &sistema::Notificaciones
}

pub fn busqueda() -> &'static dyn Modulo {
    &sistema::Busqueda
}

#[cfg(test)]
pub use pruebas::sembrar;
pub use sistema::{tareas_de_inicio, tareas_de_red};
