//! Tutorial, sincronización, usuario, notificaciones, búsqueda y tareas de inicio.

use mifutbol_core::domain::busqueda::TipoResultado;
use mifutbol_core::domain::{Module, dates};
use mifutbol_core::services::sync_service::{self, Config, Resultado};
use mifutbol_core::services::{
    actualizacion_service, backup_service, busqueda_service, clima_service, mobile_service,
    notificacion_service, recordatorios_service, reportes_service,
};

use super::ajustes::carpeta_copias;
use super::partidos::evaluar_logros;
use super::{
    Accion, Alcance, CREAR, Campo, Consulta, Contenido, Ctx, ELIMINAR, Efecto, EnTexto, Modulo,
    Res, Valores, accion, campo, celda_fecha_hora, col, dato, efecto, epoca, exige, fila, filtro,
    hecho, hecho_con, no_disponible, opciones, solo_bloques, texto, titulo,
};

fn ir_a(modulo: Module, id: i64) -> Efecto {
    Efecto {
        ir: Some((modulo, id)),
        ..Efecto::default()
    }
}

// --- Tutorial ---------------------------------------------------------------

pub struct Tutorial;

const PASOS: [(&str, &str, &[&str]); 4] = [
    (
        "Bienvenida",
        "Bienvenido a MiFutbolGPUI",
        &[
            "La aplicación guarda tu historia futbolística en una base de datos de tu equipo.",
            "El panel de inicio muestra tu próximo partido, la racha, el mes en curso y las alertas.",
            "El menú lateral abre cada módulo. En Ajustes eliges cuáles ver.",
        ],
    ),
    (
        "Recursos",
        "Carga tus recursos",
        &[
            "Antes del primer partido necesitas una cancha y una camiseta.",
            "Canchas: con latitud y longitud se completa el clima de cada partido.",
            "Botines: son opcionales; puedes fijar uno predeterminado.",
            "Equipos: el plantel usa dorsales únicos.",
        ],
    ),
    (
        "Partidos",
        "Registra un partido",
        &[
            "En Partidos, «Nuevo» abre el formulario completo.",
            "Al guardar se crea el gasto del alquiler y se actualizan estadísticas y logros.",
            "Los partidos pueden ser jugados, atajados o con goles y arco.",
        ],
    ),
    (
        "Explorar",
        "Explora y comparte",
        &[
            "Ctrl+N crea, Ctrl+F busca, Ctrl+S guarda, Esc cancela, F5 actualiza y Ctrl+K abre la búsqueda global.",
            "Todo listado se exporta a CSV, JSON, HTML y Markdown.",
            "Resumen Compartible genera un informe listo para enviar.",
        ],
    ),
];

const NOMBRES_PASOS: [&str; 4] = [PASOS[0].0, PASOS[1].0, PASOS[2].0, PASOS[3].0];

impl Modulo for Tutorial {
    fn pestanas(&self) -> &'static [&'static str] {
        &NOMBRES_PASOS
    }

    fn cargar(&self, _: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let (_, encabezado, parrafos) = PASOS[q.pestana.min(PASOS.len() - 1)];
        let mut bloques = vec![titulo(encabezado)];
        bloques.extend(parrafos.iter().map(|p| texto(*p)));
        Ok(Contenido {
            acciones: match q.pestana {
                1 => vec![
                    accion("canchas", "Ir a Canchas"),
                    accion("camisetas", "Ir a Camisetas"),
                ],
                2 => vec![accion("partidos", "Ir a Partidos")],
                _ => Vec::new(),
            },
            ..solo_bloques(bloques)
        })
    }

    fn ejecutar(
        &self,
        _: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
        _: &Valores,
    ) -> Res<Efecto> {
        match accion {
            "canchas" => Ok(ir_a(Module::Canchas, 0)),
            "camisetas" => Ok(ir_a(Module::Camisetas, 0)),
            "partidos" => Ok(ir_a(Module::Partidos, 0)),
            _ => no_disponible(),
        }
    }
}

// --- Sincronización ---------------------------------------------------------

pub struct Sincronizacion;

const SERVIDOR: Accion = accion("servidor", "Configurar servidor").form();
const ENTRAR: Accion = accion("entrar", "Iniciar sesión").form().red();
const SINCRONIZAR: Accion = accion("sincronizar", "Sincronizar ahora").red();
const SUBIR_TODO: Accion = accion("subir_todo", "Subir todo")
    .confirmar("¿Volver a enviar todos los registros al servidor?")
    .red();
const AUTO: Accion = accion("auto", "Sincronización automática");
const SALIR: Accion = accion("salir", "Cerrar sesión del servidor");
const CONSERVAR_LOCAL: Accion = accion("local", "Conservar mi versión");
const CONSERVAR_SERVIDOR: Accion = accion("remoto", "Usar la del servidor")
    .confirmar("¿Reemplazar tu versión por la del servidor?");

const fn si_no(valor: bool) -> &'static str {
    if valor { "Sí" } else { "No" }
}

fn o_guion(valor: &str) -> &str {
    if valor.is_empty() { "—" } else { valor }
}

impl Modulo for Sincronizacion {
    fn cargar(&self, cx: &mut Ctx, _: &Consulta) -> Res<Contenido> {
        let e = sync_service::estado(cx.db.conn()).txt()?;
        let con_sesion = e.config.con_sesion();
        let mut bloques = vec![
            titulo("Servidor PocketBase"),
            dato("Servidor en la red local", o_guion(&e.config.url_local)),
            dato("Servidor remoto", o_guion(&e.config.url_remota)),
            dato("Último servidor usado", o_guion(&e.config.servidor_activo)),
            dato("Correo", o_guion(&e.config.email)),
            dato("Sesión iniciada", si_no(con_sesion)),
            dato("Sincronización automática", si_no(e.config.auto_sync)),
            texto("Se sincronizan canchas, camisetas, botines y partidos."),
        ];
        let mut acciones = vec![SERVIDOR, ENTRAR];
        if con_sesion {
            acciones.extend([SINCRONIZAR, SUBIR_TODO, AUTO, SALIR]);
        }
        if let Some((registro, local, remoto)) = e.conflicto {
            bloques.extend([
                titulo("Conflicto por resolver"),
                dato("Registro", registro),
                dato("Mi versión", local),
                dato("Versión del servidor", remoto),
            ]);
            acciones.extend([CONSERVAR_LOCAL, CONSERVAR_SERVIDOR]);
        }
        Ok(Contenido {
            tarjetas: vec![
                ("Pendientes de subir", e.pendientes.to_string()),
                ("Conflictos", e.conflictos.to_string()),
                (
                    "Última sincronización",
                    o_guion(&e.config.ultima_sync).to_string(),
                ),
            ],
            acciones,
            ..solo_bloques(bloques)
        })
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
    ) -> Res<Vec<Campo>> {
        let c = Config::cargar(cx.db.conn()).txt()?;
        if accion == "servidor" {
            return Ok(vec![
                campo("local", "Servidor en la red local", &c.url_local)
                    .ayuda("http://192.168.0.10:8090"),
                campo("remoto", "Servidor remoto", &c.url_remota).ayuda("https://…"),
            ]);
        }
        Ok(vec![
            campo("correo", "Correo", &c.email),
            campo("clave", "Contraseña", "").clave(),
        ])
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        match accion {
            "servidor" => {
                sync_service::configurar(cx.db.conn(), v.txt("local"), v.txt("remoto"))?;
                hecho("Servidor guardado")
            }
            "entrar" => {
                let servidor =
                    sync_service::iniciar_sesion(cx.db.conn(), v.txt("correo"), v.crudo("clave"))?;
                hecho_con("Sesión iniciada", "Servidor", servidor)
            }
            "sincronizar" => Ok(resumen_sync(&sync_service::ejecutar(cx.db.conn_mut())?)),
            "subir_todo" => Ok(resumen_sync(&sync_service::subir_todos(cx.db.conn_mut())?)),
            "auto" => hecho(if sync_service::alternar_auto(cx.db.conn()).txt()? {
                "Sincronización automática activada"
            } else {
                "Sincronización automática desactivada"
            }),
            "salir" => {
                sync_service::cerrar_sesion(cx.db.conn()).txt()?;
                hecho("Sesión del servidor cerrada")
            }
            "local" | "remoto" => {
                sync_service::resolver_conflicto(cx.db.conn_mut(), accion == "local").txt()?;
                hecho("Conflicto resuelto")
            }
            _ => no_disponible(),
        }
    }
}

fn resumen_sync(r: &Resultado) -> Efecto {
    efecto("Sincronización terminada").bloques(vec![
        dato("Servidor", &r.servidor),
        dato("Enviados", r.enviados),
        dato("Importados", r.importados),
        dato("Eliminados", r.eliminados),
        dato("Conflictos", r.conflictos),
        dato("Errores", r.errores),
    ])
}

// --- Usuario ----------------------------------------------------------------

pub struct Usuario;

const CONTRASENA: Accion = accion("contrasena", "Cambiar contraseña").form();
const ELIMINAR_PERFIL: Accion = accion("eliminar_perfil", "Eliminar perfil").form();
const SIN_CLAVE: &str = "Déjala vacía si el perfil no tiene contraseña.";

impl Modulo for Usuario {
    fn cargar(&self, cx: &mut Ctx, _: &Consulta) -> Res<Contenido> {
        let archivo = cx
            .db
            .path()
            .map_or_else(|| "—".to_string(), |ruta| ruta.display().to_string());
        Ok(Contenido {
            acciones: vec![CONTRASENA, ELIMINAR_PERFIL],
            ..solo_bloques(vec![
                dato("Perfil", cx.perfil),
                dato("Archivo de datos", archivo),
                texto(
                    "La contraseña protege la entrada a la aplicación; no cifra el archivo de datos.",
                ),
                texto("Para agregar otro perfil, cierra la sesión y usa «Nuevo perfil»."),
            ])
        })
    }

    fn formulario(
        &self,
        _: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
    ) -> Res<Vec<Campo>> {
        let actual = campo("actual", "Contraseña actual", "")
            .clave()
            .ayuda(SIN_CLAVE);
        Ok(if accion == "contrasena" {
            vec![
                actual,
                campo("nueva", "Contraseña nueva", "")
                    .clave()
                    .ayuda("Déjala vacía para quitar la contraseña."),
                campo("repetir", "Repite la contraseña nueva", "").clave(),
            ]
        } else {
            vec![
                campo("nombre", "Nombre del perfil", "")
                    .seccion("El perfil se quita del inicio de sesión. Su archivo de datos queda en el disco: un perfil nuevo con el mismo nombre podrá abrirlo.")
                    .ayuda("Escribe el nombre del perfil para confirmar."),
                actual,
            ]
        })
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        _: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        let cuentas = cx
            .cuentas
            .ok_or_else(|| "El registro de perfiles no está disponible".to_string())?;
        match accion {
            "contrasena" => {
                if v.crudo("nueva") != v.crudo("repetir") {
                    return Err("Las contraseñas no coinciden".into());
                }
                cuentas
                    .change_password(cx.perfil, v.crudo("actual"), v.crudo("nueva"))
                    .txt()?;
                hecho("Contraseña actualizada")
            }
            "eliminar_perfil" => {
                if v.txt("nombre") != cx.perfil {
                    return Err("El nombre no coincide con el del perfil".into());
                }
                cuentas.delete_profile(cx.perfil, v.crudo("actual")).txt()?;
                Ok(efecto("Perfil eliminado").alcance(Alcance::CerrarSesion))
            }
            _ => no_disponible(),
        }
    }
}

// --- Notificaciones ---------------------------------------------------------

pub struct Notificaciones;

fn etiqueta_tipo(tipo: &str) -> &'static str {
    match tipo {
        "lesion" => "Lesión",
        "finanza" => "Finanzas",
        "torneo" => "Torneo",
        "cumpleanos" => "Cumpleaños",
        _ => "General",
    }
}

fn modulo_de_entidad(entidad: &str) -> Option<Module> {
    Some(match entidad {
        "lesion" => Module::Lesiones,
        "partido" => Module::Partidos,
        "presupuesto" => Module::Financiamiento,
        "jugador" => Module::Equipos,
        "torneo" => Module::Torneos,
        "racha" => Module::Estadisticas,
        "logro" => Module::Logros,
        _ => return None,
    })
}

impl Modulo for Notificaciones {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        let filas = notificacion_service::listar(conn, q.filtro("estado") == "1")
            .txt()?
            .into_iter()
            .map(|n| {
                let fecha = dates::parse_datetime(&n.fecha)
                    .map_or_else(|| n.fecha.as_str().into(), celda_fecha_hora);
                fila![n.id; n.leida, n.severidad_label(), n.titulo, n.mensaje, fecha]
            })
            .collect();
        Ok(Contenido {
            tarjetas: vec![(
                "Sin leer",
                notificacion_service::no_leidas(conn).txt()?.to_string(),
            )],
            columnas: vec![
                col("Leída", 70.),
                col("Severidad", 110.).tr(),
                col("Título", 200.).tr(),
                col("Mensaje", 420.),
                col("Fecha", 150.),
            ],
            filas,
            filtros: vec![filtro(q, "estado", "Estado", opciones([(1, "Sin leer")]))],
            acciones: vec![
                CREAR,
                accion("generar", "Buscar alertas"),
                accion("todas", "Marcar todas como leídas"),
                accion("abrir", "Abrir").fila(),
                accion("leer", "Marcar como leída").fila(),
                ELIMINAR,
            ],
            ..Contenido::default()
        })
    }

    fn formulario(&self, _: &mut Ctx, _: &Consulta, _: &str, _: Option<i64>) -> Res<Vec<Campo>> {
        let tipos = notificacion_service::TIPOS_MANUALES;
        Ok(vec![
            campo("titulo", "Título", ""),
            campo("mensaje", "Mensaje", "").largo(),
            campo("tipo", "Tipo", tipos[0]).opcion(opciones(
                tipos.iter().map(|tipo| (*tipo, etiqueta_tipo(tipo))),
            )),
        ])
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        let conn = cx.db.conn();
        match accion {
            "crear" => {
                if v.txt("titulo").is_empty() {
                    return Err("El título es obligatorio".into());
                }
                let (tipo, titulo, mensaje) = (v.txt("tipo"), v.txt("titulo"), v.txt("mensaje"));
                notificacion_service::crear(conn, tipo, titulo, mensaje).txt()?;
                hecho("Notificación guardada")
            }
            "eliminar" => {
                notificacion_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            "generar" => {
                let nuevas = notificacion_service::generar(conn).txt()?;
                hecho_con("Alertas revisadas", "Nuevas", nuevas)
            }
            "todas" => {
                notificacion_service::marcar(conn, None).txt()?;
                hecho("Notificaciones marcadas como leídas")
            }
            "leer" => {
                notificacion_service::marcar(conn, Some(exige(id)?)).txt()?;
                hecho("Notificaciones marcadas como leídas")
            }
            "abrir" => {
                let id = exige(id)?;
                let n = notificacion_service::listar(conn, false)
                    .txt()?
                    .into_iter()
                    .find(|n| n.id == id)
                    .ok_or_else(|| "La notificación ya no existe".to_string())?;
                let modulo = modulo_de_entidad(&n.entidad)
                    .ok_or_else(|| "La notificación no tiene un registro asociado".to_string())?;
                notificacion_service::marcar(conn, Some(id)).txt()?;
                // El id de un jugador no es el de su equipo: solo abre el módulo.
                let registro = match modulo {
                    Module::Equipos => 0,
                    _ => n.entidad_id.unwrap_or(0),
                };
                Ok(ir_a(modulo, registro))
            }
            _ => no_disponible(),
        }
    }
}

// --- Búsqueda global --------------------------------------------------------

pub struct Busqueda;

const TIPOS: [TipoResultado; 7] = [
    TipoResultado::Partido,
    TipoResultado::Camiseta,
    TipoResultado::Cancha,
    TipoResultado::Equipo,
    TipoResultado::Jugador,
    TipoResultado::Lesion,
    TipoResultado::Financiamiento,
];

/// Una fila mezcla entidades: su id combina el registro y la posición del tipo.
fn clave(tipo: TipoResultado, id: i64) -> i64 {
    id * 10
        + TIPOS
            .iter()
            .zip(0..)
            .find(|(t, _)| **t == tipo)
            .map_or(0, |(_, n)| n)
}

fn destino(clave: i64) -> Option<(Module, i64)> {
    let tipo = TIPOS.get(usize::try_from(clave % 10).ok()?)?;
    let id = clave / 10;
    Some(match tipo {
        TipoResultado::Partido => (Module::Partidos, id),
        TipoResultado::Camiseta => (Module::Camisetas, id),
        TipoResultado::Cancha => (Module::Canchas, id),
        TipoResultado::Equipo => (Module::Equipos, id),
        TipoResultado::Jugador => (Module::Equipos, 0),
        TipoResultado::Lesion => (Module::Lesiones, id),
        TipoResultado::Financiamiento => (Module::Financiamiento, id),
    })
}

impl Modulo for Busqueda {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let filas = busqueda_service::buscar(cx.db.conn(), &q.texto, 60)
            .txt()?
            .into_iter()
            .map(|r| fila![clave(r.tipo, r.id); r.tipo.label(), r.titulo, r.subtitulo])
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Tipo", 120.).tr(),
                col("Resultado", 320.),
                col("Detalle", 420.),
            ],
            filas,
            acciones: vec![accion("abrir", "Abrir").fila()],
            buscable: true,
            ..Contenido::default()
        })
    }

    fn ejecutar(
        &self,
        _: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
        _: &Valores,
    ) -> Res<Efecto> {
        match (accion, destino(exige(id)?)) {
            ("abrir", Some((modulo, id))) => Ok(ir_a(modulo, id)),
            _ => no_disponible(),
        }
    }
}

// --- Tareas de inicio -------------------------------------------------------

/// Consulta el clima de los partidos en cola y devuelve cuántos completó.
/// Usa la red: se llama con una conexión propia ([`crate::sesion::Sesion::aparte`]).
pub(super) fn procesar_clima(cx: &mut Ctx, limite: usize) -> Res<usize> {
    let mut completados = 0;
    for pendiente in clima_service::pendientes(cx.db.conn(), limite).txt()? {
        let dia = pendiente.fecha_hora.get(..10).unwrap_or_default();
        let url = clima_service::url(pendiente.latitud, pendiente.longitud, dia);
        let respuesta = clima_service::fetch_http(&url);
        let sin_red = respuesta.is_err();
        let mensaje = clima_service::procesar(cx.db.conn_mut(), (pendiente, respuesta)).txt()?;
        completados += usize::from(mensaje.is_some());
        if sin_red {
            break;
        }
    }
    Ok(completados)
}

/// Mantenimiento local al entrar a un perfil. Cada paso es independiente: un
/// fallo queda en el log y no impide usar la aplicación.
pub fn tareas_de_inicio(cx: &mut Ctx) {
    let paso = |nombre: &str, resultado: Res<()>| {
        if let Err(error) = resultado {
            tracing::warn!(tarea = nombre, %error, "falló una tarea de inicio");
        }
    };
    let ajustes = cx.db.settings().unwrap_or_default();
    paso(
        "copia",
        backup_service::backup_inicio(
            cx.db,
            &carpeta_copias(cx),
            "inicio",
            usize::try_from(ajustes.copias_dias).unwrap_or(0),
            dates::now_local(),
        )
        .map(|_| ()),
    );
    paso(
        "reporte",
        reportes_service::automatico(cx.db.conn(), &cx.paths.export_dir, ajustes.reporte_dias)
            .map(|_| ()),
    );
    paso(
        "recordatorios",
        recordatorios_service::avanzar_recurrentes(cx.db.conn())
            .txt()
            .map(|_| ()),
    );
    paso(
        "móvil",
        mobile_service::sincronizar_pendientes(cx.db.conn_mut(), &cx.paths.import_dir).map(|_| ()),
    );
    paso("logros", evaluar_logros(cx));
    paso(
        "alertas",
        notificacion_service::generar(cx.db.conn())
            .txt()
            .map(|_| ()),
    );
}

/// Una vez por día, deja una notificación si hay una versión más nueva.
fn avisar_version(cx: &Ctx) -> Res<bool> {
    let marca = cx.paths.data_dir.join(actualizacion_service::ARCHIVO_MARCA);
    if !cx.db.settings().txt()?.buscar_actualizaciones
        || !actualizacion_service::corresponde_verificar(&marca, epoca())
    {
        return Ok(false);
    }
    let release = actualizacion_service::consultar(actualizacion_service::URL_ULTIMA_RELEASE)?;
    actualizacion_service::avisar(
        cx.db.conn(),
        actualizacion_service::VERSION_ACTUAL,
        &release,
    )
    .txt()
}

/// Tareas que usan la red. Devuelve si cambió algún dato.
pub fn tareas_de_red(cx: &mut Ctx) -> Res<bool> {
    let aviso = avisar_version(cx).unwrap_or_else(|error| {
        tracing::info!(%error, "sin aviso de versiones nuevas");
        false
    });
    let clima = procesar_clima(cx, 20)?;
    let mut cambios = aviso || clima > 0;
    let config = Config::cargar(cx.db.conn()).txt()?;
    if config.auto_sync && config.con_sesion() {
        let r = sync_service::ejecutar(cx.db.conn_mut())?;
        cambios |= r.importados + r.eliminados > 0;
    }
    Ok(cambios)
}

#[cfg(test)]
mod tests {
    use super::{TIPOS, clave, destino};
    use mifutbol_core::domain::Module;

    #[test]
    fn cada_resultado_vuelve_a_su_registro() {
        for tipo in TIPOS {
            let (modulo, id) = destino(clave(tipo, 42)).expect("tipo conocido");
            assert_eq!(
                id,
                if modulo == Module::Equipos && tipo.label() == "Jugador" {
                    0
                } else {
                    42
                }
            );
        }
        assert_eq!(destino(9), None);
    }
}
