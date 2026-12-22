//! Calendario, lesiones y recordatorios.

use std::path::Path;

use mifutbol_core::db::calendario_repo;
use mifutbol_core::domain::calendario::{CalendarioState, EventoTipo};
use mifutbol_core::domain::recordatorios::{Periodicidad, Recordatorio};
use mifutbol_core::domain::{EstadoLesion, Lesion, LesionFilter, Module, dates};
use mifutbol_core::services::{lesion_service, recordatorios_service};

use super::partidos::{camisetas, lista_partidos};
use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Fila, Modulo, Res, Valores, accion, campo, celda_fecha, celda_fecha_hora, col, dato, efecto,
    exige, fila, filtro, hecho, informe, no_disponible, opcional, opciones, solo_bloques, titulo,
};

const ABRIR: Accion = accion("abrir", "Abrir").fila();

// --- Calendario -------------------------------------------------------------

pub struct Calendario;

fn mes_elegido(cx: &Ctx, q: &Consulta) -> Res<CalendarioState> {
    let mut estado = CalendarioState::default();
    if let Some((anio, mes)) = q.filtro("mes").split_once('-')
        && let (Ok(anio), Ok(mes @ 1..=12)) = (anio.parse(), mes.parse())
    {
        estado.year = anio;
        estado.month = mes;
        estado.dia = 1;
    }
    if let Ok(dia @ 1..) = q.filtro("dia").parse() {
        estado.dia = dia;
    }
    estado.dia = estado.dia.min(estado.dias_del_mes());
    estado.eventos = calendario_repo::eventos_mes(cx.db.conn(), estado.year, estado.month).txt()?;
    Ok(estado)
}

impl Modulo for Calendario {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let mes = mes_elegido(cx, q)?;
        let dia = mes.seleccionada();
        let filas = mes
            .eventos
            .iter()
            .zip(0..)
            .filter(|(evento, _)| evento.fecha == dia)
            .map(|(evento, indice)| {
                fila![indice; evento.tipo.label(), evento.titulo.as_str(), evento.detalle.as_str()]
            })
            .collect();
        Ok(Contenido {
            tarjetas: vec![
                ("Día elegido", dates::display_date(dia)),
                ("Eventos del mes", mes.eventos.len().to_string()),
            ],
            columnas: vec![
                col("Tipo", 140.).tr(),
                col("Evento", 320.),
                col("Detalle", 360.),
            ],
            filas,
            acciones: vec![
                accion("crear", "Nuevo recordatorio").form(),
                accion("hoy", "Hoy"),
                ABRIR,
            ],
            calendario: Some(mes),
            ..Contenido::default()
        })
    }

    fn formulario(&self, cx: &mut Ctx, q: &Consulta, _: &str, _: Option<i64>) -> Res<Vec<Campo>> {
        let fecha = mes_elegido(cx, q)?.seleccionada();
        Ok(campos_recordatorio(&recordatorio_vacio(fecha)))
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        match accion {
            "crear" => {
                let nuevo = leer_recordatorio(recordatorio_vacio(dates::today()), v)?;
                recordatorios_service::crear(cx.db.conn(), &nuevo).txt()?;
                hecho("Recordatorio guardado")
            }
            "hoy" => Ok(Efecto::default().filtro("mes", "").filtro("dia", "")),
            "abrir" => {
                let indice = usize::try_from(exige(id)?).txt()?;
                let mes = mes_elegido(cx, q)?;
                let evento = mes
                    .eventos
                    .get(indice)
                    .ok_or_else(|| "El evento ya no existe".to_string())?;
                let modulo = match evento.tipo {
                    EventoTipo::Partido => Module::Partidos,
                    EventoTipo::Financiamiento => Module::Financiamiento,
                    EventoTipo::Recordatorio => Module::Recordatorios,
                };
                Ok(Efecto {
                    ir: Some((modulo, evento.referencia.unwrap_or(0))),
                    ..Efecto::default()
                })
            }
            _ => no_disponible(),
        }
    }
}

// --- Lesiones ---------------------------------------------------------------

pub struct Lesiones;

const AVANZAR: Accion = accion("avanzar", "Avanzar estado").fila();

impl Modulo for Lesiones {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Lesiones", "Estadísticas"]
    }

    #[allow(clippy::cast_precision_loss)]
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        let resumen = lesion_service::estadisticas(conn).txt()?;
        if q.pestana == 1 {
            let barras = |datos: Vec<(String, i64)>| {
                Bloque::Barras(datos.into_iter().map(|(k, n)| (k, n as f64)).collect())
            };
            let mut bloques = vec![
                titulo("Por tipo"),
                barras(resumen.por_tipo),
                titulo("Por mes"),
                barras(resumen.por_mes),
            ];
            bloques.extend(informe(lesion_service::diferencias(conn).txt()?));
            return Ok(solo_bloques(bloques));
        }
        let filas = lesion_service::listar(
            conn,
            &LesionFilter {
                texto: q.texto.clone(),
                estado: EstadoLesion::from_str(q.filtro("estado")).ok(),
                ..LesionFilter::default()
            },
        )
        .txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Fecha", 140.),
                col("Jugador", 160.),
                col("Tipo", 160.),
                col("Estado", 130.).tr(),
                col("Camiseta", 140.),
                col("Partido", 200.),
            ],
            filas: filas
                .into_iter()
                .map(|l| {
                    fila![l.id; celda_fecha_hora(l.fecha), l.jugador, l.tipo, l.estado.label(),
                        l.camiseta, l.partido]
                })
                .collect(),
            tarjetas: vec![
                ("Total", resumen.total.to_string()),
                ("Activas", resumen.activas.to_string()),
                ("Recuperadas", resumen.recuperadas.to_string()),
                (
                    "Días entre lesiones",
                    resumen
                        .promedio_dias
                        .map_or_else(|| "—".to_string(), |dias| format!("{dias:.1}")),
                ),
            ],
            filtros: vec![filtro(
                q,
                "estado",
                "Estado",
                opciones(EstadoLesion::ALL.iter().map(|e| (e.as_str(), e.label()))),
            )],
            acciones: vec![CREAR, AVANZAR, EDITAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let l = lesion_service::obtener(cx.db.conn(), id).txt()?;
        Ok(vec![
            titulo(&l.tipo),
            dato("Jugador", &l.jugador),
            dato("Fecha", dates::display_datetime(l.fecha)),
            dato("Estado", l.estado.label()),
            dato("Descripción", &l.descripcion),
        ])
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let actual = match id {
            Some(id) => Some(lesion_service::obtener(cx.db.conn(), id).txt()?),
            None => None,
        };
        let lista = camisetas(cx, actual.as_ref().map(|l| l.camiseta_id))?;
        if lista.is_empty() {
            return Err("Para registrar una lesión necesitas una camiseta activa".into());
        }
        let l = actual.unwrap_or_else(|| Lesion {
            id: 0,
            jugador: cx.perfil.to_string(),
            tipo: String::new(),
            descripcion: String::new(),
            fecha: dates::now_local(),
            camiseta_id: lista[0].0.parse().unwrap_or(0),
            estado: EstadoLesion::Activa,
            partido_id: None,
        });
        let mut partidos = vec![(String::new(), "Sin partido".to_string())];
        partidos.extend(lista_partidos(cx)?);
        Ok(vec![
            campo("jugador", "Jugador", &l.jugador),
            campo("tipo", "Tipo", &l.tipo).ayuda("Ejemplo: esguince, desgarro"),
            campo("fecha", "Fecha y hora", dates::display_datetime(l.fecha))
                .ayuda("DD/MM/AAAA HH:MM"),
            campo("estado", "Estado", l.estado.as_str()).opcion(opciones(
                EstadoLesion::ALL.iter().map(|e| (e.as_str(), e.label())),
            )),
            campo("camiseta", "Camiseta", l.camiseta_id).opcion(lista),
            campo("partido", "Partido", opcional(l.partido_id)).opcion(partidos),
            campo("descripcion", "Descripción", &l.descripcion).largo(),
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
            "crear" | "editar" => {
                let mut l = Lesion {
                    id: id.unwrap_or(0),
                    jugador: v.s("jugador"),
                    tipo: v.s("tipo"),
                    descripcion: v.s("descripcion"),
                    fecha: v.fecha_hora("fecha")?,
                    camiseta_id: v.int("camiseta")?,
                    estado: EstadoLesion::from_str(v.txt("estado")).txt()?,
                    partido_id: v.int_opc("partido")?,
                };
                if id.is_some() {
                    lesion_service::actualizar(conn, &l).txt()?;
                } else {
                    lesion_service::crear(conn, &mut l).txt()?;
                }
                hecho(if lesion_service::fecha_futura(&l) {
                    "Lesión guardada con una fecha futura"
                } else {
                    "Lesión guardada"
                })
            }
            "avanzar" => {
                lesion_service::actualizar_estado(conn, exige(id)?).txt()?;
                hecho("Estado actualizado")
            }
            "eliminar" => {
                lesion_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

// --- Recordatorios ----------------------------------------------------------

pub struct Recordatorios;

const COMPLETAR: Accion = accion("completar", "Completar / reabrir").fila();
const EXPORTAR_JSON: Accion = accion("exportar_json", "Exportar JSON");
const IMPORTAR_JSON: Accion = accion("importar_json", "Importar JSON").archivo();

impl Modulo for Recordatorios {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Recordatorios", "Agenda"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        if q.pestana == 1 {
            let filas: Vec<Fila> = recordatorios_service::agenda(conn)
                .txt()?
                .into_iter()
                .zip(1..)
                .map(|(e, n)| fila![n; celda_fecha(e.fecha), e.hora, e.tipo, e.titulo])
                .collect();
            return Ok(Contenido {
                columnas: vec![
                    col("Fecha", 120.),
                    col("Hora", 80.),
                    col("Tipo", 140.).tr(),
                    col("Evento", 380.),
                ],
                filas,
                ..Contenido::default()
            });
        }
        let todos = recordatorios_service::listar(conn).txt()?;
        let tematicas = recordatorios_service::tematicas(&todos);
        let (tematica, estado) = (q.filtro("tematica"), q.filtro("estado"));
        let buscado = q.texto.to_lowercase();
        let filas = todos
            .into_iter()
            .filter(|r| tematica.is_empty() || r.tematica == tematica)
            .filter(|r| estado.is_empty() || r.completado == (estado == "1"))
            .filter(|r| {
                buscado.is_empty()
                    || r.titulo.to_lowercase().contains(&buscado)
                    || r.nota.to_lowercase().contains(&buscado)
            })
            .map(|r| {
                fila![r.id; celda_fecha(r.fecha), r.hora, r.titulo, r.tematica,
                    r.periodicidad.label(), r.completado, r.nota]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Fecha", 110.),
                col("Hora", 70.),
                col("Título", 220.),
                col("Temática", 130.),
                col("Frecuencia", 110.).tr(),
                col("Listo", 70.),
                col("Nota", 260.),
            ],
            filas,
            filtros: vec![
                filtro(
                    q,
                    "estado",
                    "Estado",
                    opciones([(0, "Pendientes"), (1, "Completados")]),
                ),
                filtro(
                    q,
                    "tematica",
                    "Temática",
                    opciones(tematicas.iter().map(|t| (t, t))),
                ),
            ],
            acciones: vec![
                CREAR,
                EXPORTAR_JSON,
                IMPORTAR_JSON,
                COMPLETAR,
                EDITAR,
                ELIMINAR,
            ],
            buscable: true,
            ..Contenido::default()
        })
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let r = match id {
            Some(id) => recordatorio(cx, id)?,
            None => recordatorio_vacio(dates::today()),
        };
        Ok(campos_recordatorio(&r))
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        match accion {
            "crear" => {
                let nuevo = leer_recordatorio(recordatorio_vacio(dates::today()), v)?;
                recordatorios_service::crear(cx.db.conn(), &nuevo).txt()?;
                hecho("Recordatorio guardado")
            }
            "editar" => {
                let item = leer_recordatorio(recordatorio(cx, exige(id)?)?, v)?;
                recordatorios_service::actualizar(cx.db.conn(), &item).txt()?;
                hecho("Recordatorio guardado")
            }
            "completar" => {
                let item = recordatorio(cx, exige(id)?)?;
                recordatorios_service::completar(cx.db.conn(), &item, !item.completado).txt()?;
                hecho("Estado actualizado")
            }
            "eliminar" => {
                recordatorios_service::eliminar(cx.db.conn(), exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            "exportar_json" => {
                let ruta =
                    recordatorios_service::exportar(cx.db.conn(), &cx.paths.export_dir).txt()?;
                Ok(efecto("Exportación lista").bloques(vec![dato("Archivo", ruta.display())]))
            }
            "importar_json" => {
                let ruta = Path::new(v.txt("archivo"));
                let (cantidad, avisos) =
                    recordatorios_service::importar(cx.db.conn_mut(), ruta, false).txt()?;
                let mut bloques = vec![dato("Importados", cantidad)];
                bloques.extend(avisos.into_iter().map(Bloque::Texto));
                Ok(efecto("Importación terminada").bloques(bloques))
            }
            _ => no_disponible(),
        }
    }
}

fn recordatorio(cx: &Ctx, id: i64) -> Res<Recordatorio> {
    recordatorios_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "El recordatorio ya no existe".to_string())
}

fn recordatorio_vacio(fecha: dates::Date) -> Recordatorio {
    Recordatorio {
        id: 0,
        titulo: String::new(),
        nota: String::new(),
        fecha,
        hora: String::new(),
        periodicidad: Periodicidad::UnaVez,
        tematica: String::new(),
        completado: false,
        ultima_gen: String::new(),
    }
}

fn campos_recordatorio(r: &Recordatorio) -> Vec<Campo> {
    vec![
        campo("titulo", "Título", &r.titulo),
        campo("fecha", "Fecha", dates::display_date(r.fecha)).ayuda("DD/MM/AAAA"),
        campo("hora", "Hora", &r.hora).ayuda("HH:MM"),
        campo("frecuencia", "Frecuencia", r.periodicidad.as_i64()).opcion(opciones(
            Periodicidad::ALL.iter().map(|p| (p.as_i64(), p.label())),
        )),
        campo("tematica", "Temática", &r.tematica),
        campo("nota", "Nota", &r.nota).largo(),
    ]
}

fn leer_recordatorio(mut r: Recordatorio, v: &Valores) -> Res<Recordatorio> {
    r.titulo = v.s("titulo");
    r.fecha = v.fecha("fecha")?;
    r.hora = match v.txt("hora") {
        "" => String::new(),
        hora => dates::parse_time(hora)
            .map(|h| format!("{:02}:{:02}", h.hour(), h.minute()))
            .ok_or_else(|| format!("Hora inválida: «{hora}» (usa HH:MM)"))?,
    };
    r.periodicidad = Periodicidad::from_i64(v.int("frecuencia")?);
    r.tematica = v.s("tematica");
    r.nota = v.s("nota");
    Ok(r)
}
