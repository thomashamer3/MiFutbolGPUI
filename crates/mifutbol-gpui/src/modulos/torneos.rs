//! Torneos y temporadas.

use mifutbol_core::db::torneo_repo;
use mifutbol_core::domain::temporadas::Temporada;
use mifutbol_core::domain::torneos::TipoTorneo;
use mifutbol_core::domain::{EquipoFilter, dates};
use mifutbol_core::services::{equipo_service, temporadas_service, torneos_service};

use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Filtro, Modulo, Opciones, Res, Tipo, Valores, accion, campo, celda_fecha, col, exige, fila,
    hecho, hecho_con, informe, no_disponible, opciones, selector,
};

// --- Torneos ----------------------------------------------------------------

pub struct Torneos;

const EQUIPOS: Accion = accion("equipos", "Elegir equipos").fila().form();
const ASOCIAR: Accion = accion("asociar", "Inscribir todos los equipos").fila();
const FIXTURE: Accion = accion("fixture", "Generar fixture")
    .fila()
    .confirmar("¿Generar el fixture? Reemplaza los partidos y resultados actuales del torneo.");
const FINALIZAR: Accion = accion("finalizar", "Finalizar torneo")
    .fila()
    .confirmar("¿Finalizar el torneo y guardar la tabla en el historial?");
const RESULTADO: Accion = accion("editar", "Cargar resultado").fila().form();

fn elegir_torneo(cx: &Ctx, q: &Consulta) -> Res<Filtro> {
    let lista = torneos_service::listar(cx.db.conn()).txt()?;
    Ok(selector(
        q,
        "torneo",
        "Torneo",
        opciones(lista.into_iter().map(|t| (t.id, t.nombre))),
    ))
}

impl Modulo for Torneos {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Torneos", "Fixture", "Posiciones", "Historial"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 0 {
            return torneos(cx, q);
        }
        let filtro = elegir_torneo(cx, q)?;
        let mut contenido = match filtro.valor.parse() {
            Ok(id) => tabla_de_torneo(cx, q.pestana, id)?,
            Err(_) => Contenido::default(),
        };
        contenido.filtros = vec![filtro];
        Ok(contenido)
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        if q.pestana != 0 {
            return Ok(Vec::new());
        }
        Ok(informe(torneos_service::reporte(cx.db.conn(), id).txt()?))
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        if accion == "equipos" {
            return equipos_del_torneo(cx, exige(id)?);
        }
        if q.pestana == 1 {
            let (local, visitante, goles_local, goles_visitante) =
                torneo_repo::get_partido(cx.db.conn(), exige(id)?).txt()?;
            return Ok(vec![
                campo("local", "Goles del local", goles_local.max(0)).ayuda(local),
                campo("visitante", "Goles del visitante", goles_visitante.max(0)).ayuda(visitante),
            ]);
        }
        let (nombre, tipo) = match id {
            Some(id) => {
                let t = torneos_service::ficha(cx.db.conn(), id).txt()?.torneo;
                (t.nombre, t.tipo)
            }
            None => (String::new(), TipoTorneo::SoloIda),
        };
        Ok(vec![
            campo("nombre", "Nombre", nombre),
            campo("tipo", "Formato", tipo.as_i64()).opcion(opciones(
                TipoTorneo::ALL.iter().map(|t| (t.as_i64(), t.label())),
            )),
        ])
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
        v: &Valores,
    ) -> Res<Efecto> {
        let conn = cx.db.conn();
        match (q.pestana, accion) {
            (1, "editar") => {
                torneos_service::registrar_resultado(
                    conn,
                    exige(id)?,
                    v.int("local")?,
                    v.int("visitante")?,
                )
                .txt()?;
                hecho("Resultado guardado")
            }
            (0, "crear") => {
                let tipo = TipoTorneo::from_i64(v.int("tipo")?);
                torneos_service::crear(conn, v.txt("nombre"), tipo).txt()?;
                hecho("Torneo guardado")
            }
            (0, "editar") => {
                let tipo = TipoTorneo::from_i64(v.int("tipo")?);
                torneos_service::actualizar(conn, exige(id)?, v.txt("nombre"), tipo).txt()?;
                hecho("Torneo guardado")
            }
            (0, "eliminar") => {
                torneos_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            (0, "equipos") => {
                let equipos: Vec<i64> = v.lista("equipos").collect();
                torneos_service::fijar_equipos(conn, exige(id)?, &equipos).txt()?;
                hecho_con(
                    "Equipos guardados; genera el fixture para incluir a los nuevos",
                    "Equipos",
                    equipos.len(),
                )
            }
            (0, "asociar") => {
                let cantidad = torneos_service::asociar_todos(conn, exige(id)?).txt()?;
                hecho_con("Equipos inscriptos", "Equipos", cantidad)
            }
            (0, "fixture") => {
                let cantidad = torneos_service::generar_fixture(conn, exige(id)?).txt()?;
                hecho_con("Fixture generado", "Partidos", cantidad)
            }
            (0, "finalizar") => {
                torneos_service::finalizar(conn, exige(id)?).txt()?;
                hecho("Torneo finalizado")
            }
            _ => no_disponible(),
        }
    }
}

/// Los equipos activos y los que ya participan, aunque estén inactivos.
fn equipos_del_torneo(cx: &Ctx, id: i64) -> Res<Vec<Campo>> {
    let conn = cx.db.conn();
    let inscriptos: Vec<i64> = torneo_repo::equipos(conn, id)
        .txt()?
        .into_iter()
        .map(|equipo| equipo.id)
        .collect();
    let lista = equipo_service::listar(conn, &EquipoFilter::default())
        .txt()?
        .into_iter()
        .filter(|equipo| equipo.activa || inscriptos.contains(&equipo.id))
        .map(|equipo| (equipo.id, equipo.nombre));
    let valor = inscriptos
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    Ok(vec![
        campo("equipos", "Equipos que participan", valor)
            .tipo(Tipo::Multi(opciones(lista)))
            .ayuda("Quitar un equipo borra sus partidos pendientes del torneo."),
    ])
}

fn torneos(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let buscado = q.texto.to_lowercase();
    let filas = torneos_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .filter(|t| t.nombre.to_lowercase().contains(&buscado))
        .map(|t| fila![t.id; t.nombre, t.tipo.label(), t.cantidad_equipos, t.fase_actual])
        .collect();
    Ok(Contenido {
        columnas: vec![
            col("Nombre", 240.),
            col("Formato", 130.).tr(),
            col("Equipos", 90.).num(),
            col("Fase", 160.).tr(),
        ],
        filas,
        acciones: vec![
            CREAR, EQUIPOS, ASOCIAR, FIXTURE, FINALIZAR, EDITAR, ELIMINAR,
        ],
        buscable: true,
        ficha: true,
        ..Contenido::default()
    })
}

fn tabla_de_torneo(cx: &Ctx, pestana: usize, id: i64) -> Res<Contenido> {
    let conn = cx.db.conn();
    if pestana == 3 {
        let filas = torneo_repo::historial(conn, id)
            .txt()?
            .into_iter()
            .zip(1..)
            .map(|(h, n)| {
                fila![n; h.posicion, h.equipo, h.pj, h.pg, h.pe, h.pp, h.gf, h.gc, h.gf - h.gc]
            })
            .collect();
        return Ok(Contenido {
            columnas: columnas_posiciones(false),
            filas,
            ..Contenido::default()
        });
    }
    let ficha = torneos_service::ficha(conn, id).txt()?;
    if pestana == 2 {
        return Ok(Contenido {
            columnas: columnas_posiciones(true),
            filas: ficha
                .tabla
                .into_iter()
                .zip(1_i64..)
                .map(|(s, puesto)| {
                    fila![s.equipo_id; puesto, s.equipo, s.pj, s.pg, s.pe, s.pp, s.gf, s.gc, s.dif,
                        s.puntos]
                })
                .collect(),
            ..Contenido::default()
        });
    }
    Ok(Contenido {
        tarjetas: vec![
            ("Equipos", ficha.equipos.len().to_string()),
            (
                "Partidos jugados",
                format!("{} / {}", ficha.jugados(), ficha.partidos.len()),
            ),
        ],
        columnas: vec![
            col("Local", 220.),
            col("Marcador", 100.),
            col("Visitante", 220.),
            col("Estado", 120.).tr(),
            col("Fase", 140.).tr(),
        ],
        filas: ficha
            .partidos
            .into_iter()
            .map(|p| {
                let marcador = if p.goles_local < 0 || p.goles_visitante < 0 {
                    "—".to_string()
                } else {
                    format!("{} - {}", p.goles_local, p.goles_visitante)
                };
                fila![p.id; p.local, marcador, p.visitante, p.estado, p.fase]
            })
            .collect(),
        acciones: vec![RESULTADO],
        ..Contenido::default()
    })
}

fn columnas_posiciones(puntos: bool) -> Vec<super::Col> {
    let mut columnas = vec![
        col("Puesto", 80.).num(),
        col("Equipo", 220.),
        col("PJ", 60.).num(),
        col("PG", 60.).num(),
        col("PE", 60.).num(),
        col("PP", 60.).num(),
        col("GF", 60.).num(),
        col("GC", 60.).num(),
        col("DG", 60.).num(),
    ];
    if puntos {
        columnas.push(col("Puntos", 80.).num());
    }
    columnas
}

// --- Temporadas -------------------------------------------------------------

pub struct Temporadas;

const ASOCIAR_TORNEOS: Accion = accion("asociar", "Asociar torneos").fila();

fn lista_temporadas(cx: &Ctx) -> Res<Opciones> {
    Ok(opciones(
        temporadas_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .map(|t| (t.id, t.nombre)),
    ))
}

impl Modulo for Temporadas {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Temporadas", "Comparar"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 1 {
            return comparar(cx, q);
        }
        let buscado = q.texto.to_lowercase();
        let filas = temporadas_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .filter(|t| t.nombre.to_lowercase().contains(&buscado))
            .map(|t| {
                fila![t.id; t.nombre, t.anio, celda_fecha(t.fecha_inicio), celda_fecha(t.fecha_fin),
                    t.estado, t.descripcion]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 200.),
                col("Año", 70.).num(),
                col("Inicio", 110.),
                col("Fin", 110.),
                col("Estado", 110.).tr(),
                col("Descripción", 240.),
            ],
            filas,
            acciones: vec![CREAR, ASOCIAR_TORNEOS, EDITAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        if q.pestana != 0 {
            return Ok(Vec::new());
        }
        Ok(informe(
            temporadas_service::reporte(cx.db.conn(), id).txt()?,
        ))
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let t = match id {
            Some(id) => temporadas_service::ficha(cx.db.conn(), id).txt()?.temporada,
            None => temporada_vacia(),
        };
        Ok(vec![
            campo("nombre", "Nombre", &t.nombre),
            campo("anio", "Año", t.anio),
            campo("inicio", "Inicio", dates::display_date(t.fecha_inicio)).ayuda("DD/MM/AAAA"),
            campo("fin", "Fin", dates::display_date(t.fecha_fin)).ayuda("DD/MM/AAAA"),
            campo("descripcion", "Descripción", &t.descripcion).largo(),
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
                let t = Temporada {
                    id: id.unwrap_or(0),
                    nombre: v.s("nombre"),
                    anio: v.int("anio")?,
                    fecha_inicio: v.fecha("inicio")?,
                    fecha_fin: v.fecha("fin")?,
                    descripcion: v.s("descripcion"),
                    ..temporada_vacia()
                };
                if id.is_some() {
                    temporadas_service::actualizar(conn, &t).txt()?;
                } else {
                    temporadas_service::crear(conn, &t).txt()?;
                }
                hecho("Temporada guardada")
            }
            "eliminar" => {
                temporadas_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            "asociar" => {
                let cantidad = temporadas_service::asociar_torneos(conn, exige(id)?).txt()?;
                hecho_con("Torneos asociados", "Torneos", cantidad)
            }
            _ => no_disponible(),
        }
    }
}

fn comparar(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let lista = lista_temporadas(cx)?;
    let a = selector(q, "a", "Temporada A", lista.clone());
    // Por defecto compara con la siguiente de la lista.
    let mut b = selector(q, "b", "Temporada B", lista);
    if q.filtro("b").is_empty()
        && let Some((segunda, _)) = b.opciones.get(1)
    {
        b.valor = segunda.clone();
    }
    let filas = match (a.valor.parse(), b.valor.parse()) {
        (Ok(a), Ok(b)) => temporadas_service::comparar(cx.db.conn(), a, b)
            .txt()?
            .filas
            .into_iter()
            .zip(1..)
            .map(|((metrica, a, b), n)| fila![n; metrica, a, b])
            .collect(),
        _ => Vec::new(),
    };
    Ok(Contenido {
        columnas: vec![
            col("Métrica", 240.).tr(),
            col("Temporada A", 200.),
            col("Temporada B", 200.),
        ],
        filas,
        filtros: vec![a, b],
        ..Contenido::default()
    })
}

fn temporada_vacia() -> Temporada {
    let hoy = dates::today();
    let anio = i32::from(hoy.year());
    Temporada {
        id: 0,
        nombre: String::new(),
        anio: i64::from(anio),
        fecha_inicio: dates::fecha(anio, 1, 1).unwrap_or(hoy),
        fecha_fin: dates::fecha(anio, 12, 31).unwrap_or(hoy),
        estado: "Activa".to_string(),
        descripcion: String::new(),
    }
}
