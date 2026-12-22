//! Estadísticas, logros, récords, análisis y entrenador.

use mifutbol_core::db::estadisticas_repo;
use mifutbol_core::db::reportes_repo::FiltroPartidos;
use mifutbol_core::domain::analisis::{Metrica, Promedios};
use mifutbol_core::domain::comparador::{Lado, TipoComparacion};
use mifutbol_core::domain::models::{PeriodoStats, PromedioGrupo};
use mifutbol_core::domain::quimica::Dupla;
use mifutbol_core::domain::{CanchaFilter, Module, Resultado, dates};
use mifutbol_core::services::reportes_service::{self, TipoReporte};
use mifutbol_core::services::{
    analisis_service, cancha_service, comparador_service, entrenador_service, logros_service,
    quimica_service, records_service,
};

use super::partidos::camisetas;
use super::{
    Accion, Bloque, CREAR, Campo, Celda, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto,
    EnTexto, Modulo, Res, Valores, accion, campo, col, dato, efecto, exige, fila, filtro, hecho,
    informe, no_disponible, opciones, selector, solo_bloques, texto, titulo,
};

fn grupo(nombre: &str, datos: Vec<PromedioGrupo>) -> [Bloque; 2] {
    [
        titulo(nombre),
        Bloque::Barras(
            datos
                .into_iter()
                .map(|g| (format!("{} ({})", g.clave, g.partidos), g.promedio))
                .collect(),
        ),
    ]
}

/// Serie en orden cronológico, numerada desde 1.
fn tendencia(valores: Vec<f64>) -> [Bloque; 2] {
    [
        titulo("Tendencia"),
        Bloque::Linea(
            valores
                .into_iter()
                .zip(1..)
                .map(|(valor, n)| (n.to_string(), valor))
                .collect(),
        ),
    ]
}

fn dec(valor: f64) -> String {
    format!("{valor:.2}")
}

// --- Estadísticas -----------------------------------------------------------

pub struct Estadisticas;

const REPORTE_HTML: Accion = accion("reporte_html", "Generar reporte HTML");
const REPORTE_TXT: Accion = accion("reporte_txt", "Generar rendimiento TXT");
const REPORTE_AUTO: Accion = accion("reporte_auto", "Reportes automáticos").form();

/// Cada cuántos días se genera solo el reporte general, al entrar al perfil.
const FRECUENCIAS: [(i64, &str); 4] = [
    (0, "Nunca"),
    (1, "Cada día"),
    (7, "Cada semana"),
    (30, "Cada mes"),
];

impl Modulo for Estadisticas {
    fn pestanas(&self) -> &'static [&'static str] {
        &[
            "Generales",
            "Por mes",
            "Por año",
            "Rendimiento",
            "Canchas",
            "Goles",
            "Meta",
            "Contexto",
            "Posiciones",
            "Filtros",
            "Reportes",
        ]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        match q.pestana {
            0 => generales(cx),
            1 => Ok(periodos(estadisticas_repo::por_mes(conn).txt()?)),
            2 => Ok(periodos(estadisticas_repo::por_anio(conn).txt()?)),
            3 => {
                let r = estadisticas_repo::rendimiento(conn).txt()?;
                let mut bloques = vec![dato("Rendimiento promedio", dec(r.promedio))];
                bloques.extend(tendencia(r.tendencia));
                for (nombre, datos) in [
                    ("Por clima", r.por_clima),
                    ("Por día de la semana", r.por_dia_semana),
                    ("Por franja", r.por_franja),
                    ("Por cansancio", r.por_cansancio),
                    ("Por ánimo", r.por_animo),
                    ("Por intensidad", r.por_intensidad),
                    ("Por dolor", r.por_dolor),
                    ("Por arbitraje", r.por_arbitraje),
                    ("Por temperatura", r.por_temperatura),
                ] {
                    bloques.extend(grupo(nombre, datos));
                }
                Ok(solo_bloques(bloques))
            }
            4 => canchas(cx),
            5 => {
                let g = estadisticas_repo::goles(conn).txt()?;
                let mut bloques = vec![
                    dato("Goles por partido", dec(g.promedio_goles)),
                    dato("Asistencias por partido", dec(g.promedio_asistencias)),
                    dato("Goles con cansancio alto", dec(g.goles_cansancio_alto)),
                    dato("Goles con cansancio bajo", dec(g.goles_cansancio_bajo)),
                    dato("Eficiencia", dec(g.eficiencia)),
                    dato("Efectividad", dec(g.efectividad)),
                    dato("Partidos atípicos", g.atipicos),
                    dato("Exigentes bien rendidos", g.exigentes_bien),
                    dato("Fáciles mal rendidos", g.faciles_mal),
                ];
                bloques.extend(grupo("Por clima", g.por_clima));
                bloques.extend(grupo("Por franja", g.por_franja));
                Ok(solo_bloques(bloques))
            }
            6 => meta(cx),
            7 => Ok(solo_bloques(informe(
                reportes_service::contexto(conn).txt()?,
            ))),
            8 => Ok(solo_bloques(informe(
                reportes_service::tabla_posiciones(conn).txt()?,
            ))),
            9 => filtros_avanzados(cx, q),
            _ => {
                let dias = cx.db.settings().txt()?.reporte_dias;
                let frecuencia = FRECUENCIAS
                    .iter()
                    .find(|(valor, _)| *valor == dias)
                    .map_or_else(
                        || format!("{dias} días"),
                        |(_, nombre)| (*nombre).to_string(),
                    );
                let mut bloques = vec![dato("Reporte general automático", frecuencia)];
                bloques.extend(informe(
                    reportes_service::generados(conn, &cx.paths.export_dir).txt()?,
                ));
                Ok(Contenido {
                    acciones: vec![REPORTE_HTML, REPORTE_TXT, REPORTE_AUTO],
                    ..solo_bloques(bloques)
                })
            }
        }
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, _: Option<i64>) -> Res<Vec<Campo>> {
        let dias = cx.db.settings().txt()?.reporte_dias;
        Ok(vec![
            campo("dias", "Generar el reporte general", dias)
                .opcion(opciones(FRECUENCIAS))
                .ayuda("Se genera al entrar al perfil y queda en la carpeta de exportaciones."),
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
        let tipo = match accion {
            "reporte_html" => TipoReporte::GeneralHtml,
            "reporte_txt" => TipoReporte::RendimientoTxt,
            "reporte_auto" => {
                let mut ajustes = cx.db.settings().txt()?;
                ajustes.reporte_dias = v.int("dias")?;
                cx.db.save_settings(&ajustes).txt()?;
                return hecho("Reportes automáticos guardados");
            }
            _ => return no_disponible(),
        };
        let ruta = reportes_service::generar(cx.db.conn(), &cx.paths.export_dir, tipo)?;
        Ok(efecto("Reporte generado").abrir(ruta))
    }
}

fn generales(cx: &Ctx) -> Res<Contenido> {
    let conn = cx.db.conn();
    let g = estadisticas_repo::generales(conn).txt()?;
    let mut bloques = vec![
        dato("Goles por partido", dec(g.promedio_goles)),
        dato("Asistencias por partido", dec(g.promedio_asistencias)),
        dato("Rendimiento promedio", dec(g.promedio_rendimiento)),
        dato("Consistencia", dec(g.consistencia)),
        dato("Mejor racha", g.mejor_racha),
        dato(
            "Racha actual",
            g.racha_actual
                .map_or_else(|| "—".to_string(), |(tipo, n)| format!("{n} · {tipo}")),
        ),
        dato("Mejor partido", g.mejor_partido.as_deref().unwrap_or("—")),
        dato("Peor partido", g.peor_partido.as_deref().unwrap_or("—")),
        titulo("Récords"),
    ];
    for (nombre, valor) in estadisticas_repo::records(conn).txt()? {
        bloques.push(texto(format!("{nombre}: {valor}")));
    }
    Ok(Contenido {
        tarjetas: vec![
            ("Partidos", g.total.to_string()),
            ("Goles", g.goles.to_string()),
            ("Asistencias", g.asistencias.to_string()),
            (
                "V / E / D",
                format!("{} / {} / {}", g.victorias, g.empates, g.derrotas),
            ),
            ("% de victorias", format!("{:.1}%", g.porcentaje_victorias)),
        ],
        ..solo_bloques(bloques)
    })
}

#[allow(clippy::cast_precision_loss)]
fn periodos(datos: Vec<PeriodoStats>) -> Contenido {
    let goles = datos
        .iter()
        .map(|p| (p.clave.clone(), p.goles as f64))
        .collect();
    Contenido {
        columnas: vec![
            col("Período", 140.),
            col("Partidos", 100.).num(),
            col("Goles", 100.).num(),
            col("Asistencias", 110.).num(),
            col("Rendimiento", 120.).num(),
        ],
        filas: datos
            .into_iter()
            .zip(1..)
            .map(|(p, n)| fila![n; p.clave, p.partidos, p.goles, p.asistencias, p.rendimiento])
            .collect(),
        bloques: vec![titulo("Goles por período"), Bloque::Barras(goles)],
        ..Contenido::default()
    }
}

fn canchas(cx: &Ctx) -> Res<Contenido> {
    let c = estadisticas_repo::canchas(cx.db.conn()).txt()?;
    let mut bloques = Vec::new();
    for (nombre, datos) in [
        ("Techadas y descubiertas", c.por_techada),
        ("Por tipo", c.por_tipo),
        ("Por superficie", c.por_superficie),
        ("Por franja", c.por_franja),
        ("Por localidad", c.por_localidad),
    ] {
        bloques.extend(grupo(nombre, datos));
    }
    Ok(Contenido {
        tarjetas: vec![
            ("Canchas", c.total.to_string()),
            ("Activas", c.activas.to_string()),
            ("Partidos", c.partidos.to_string()),
        ],
        columnas: vec![
            col("Cancha", 220.),
            col("Partidos", 100.).num(),
            col("Goles", 90.).num(),
            col("Asistencias", 110.).num(),
            col("Rendimiento", 120.).num(),
        ],
        filas: c
            .ranking
            .into_iter()
            .zip(1..)
            .map(|(r, n)| fila![n; r.nombre, r.partidos, r.goles, r.asistencias, r.rendimiento])
            .collect(),
        ..solo_bloques(bloques)
    })
}

fn meta(cx: &Ctx) -> Res<Contenido> {
    let m = estadisticas_repo::meta(cx.db.conn()).txt()?;
    let contexto = |c: Option<(String, f64)>| {
        c.map_or_else(
            || "—".to_string(),
            |(nombre, v)| format!("{nombre} ({v:.2})"),
        )
    };
    let mut bloques = vec![
        dato("Rendimiento promedio", dec(m.promedio)),
        dato("Desvío estándar", dec(m.desvio)),
        dato("Coeficiente de variación", dec(m.cv)),
        dato("Mínimo", m.minimo),
        dato("Máximo", m.maximo),
        dato("Valores atípicos", m.outliers),
        dato("Rendimiento con cansancio alto", dec(m.cansancio_alto)),
        dato("Rendimiento con cansancio bajo", dec(m.cansancio_bajo)),
        dato("Rendimiento con ánimo alto", dec(m.animo_alto)),
        dato("Rendimiento con ánimo bajo", dec(m.animo_bajo)),
        dato("Goles por partido", dec(m.goles_por_partido)),
        dato("Asistencias por partido", dec(m.asistencias_por_partido)),
        dato("Mejor contexto", contexto(m.mejor_contexto)),
        dato("Peor contexto", contexto(m.peor_contexto)),
    ];
    bloques.extend(tendencia(m.tendencia));
    Ok(solo_bloques(bloques))
}

fn filtros_avanzados(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let conn = cx.db.conn();
    let hoy = dates::today();
    let desde = match q.filtro("periodo") {
        "30" => Some(dates::sumar_dias(hoy, -30)),
        "90" => Some(dates::sumar_dias(hoy, -90)),
        "365" => Some(dates::sumar_dias(hoy, -365)),
        _ => None,
    };
    let reporte = reportes_service::filtrar(
        conn,
        &FiltroPartidos {
            desde,
            hasta: None,
            resultado: q.id("resultado"),
            cancha_id: q.id("cancha"),
            cansancio_alto: q.filtro("cansancio") == "1",
        },
    )
    .txt()?;
    let lista_canchas = cancha_service::listar(conn, &CanchaFilter::default()).txt()?;
    Ok(Contenido {
        filtros: vec![
            filtro(
                q,
                "periodo",
                "Período",
                opciones([
                    ("30", "Últimos 30 días"),
                    ("90", "Últimos 90 días"),
                    ("365", "Últimos 365 días"),
                ]),
            ),
            filtro(
                q,
                "resultado",
                "Resultado",
                opciones(Resultado::ALL.iter().map(|r| (r.as_i64(), r.label()))),
            ),
            filtro(
                q,
                "cancha",
                "Cancha",
                opciones(lista_canchas.into_iter().map(|c| (c.id, c.nombre))),
            ),
            filtro(
                q,
                "cansancio",
                "Cansancio",
                opciones([(1, "Solo cansancio alto")]),
            ),
        ],
        ..solo_bloques(informe(reporte))
    })
}

// --- Logros -----------------------------------------------------------------

pub struct Logros;

impl Modulo for Logros {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let progresos = logros_service::listar(cx.db.conn(), q.id("camiseta")).txt()?;
        let mut categorias: Vec<&str> =
            progresos.iter().map(|p| p.def.categoria.as_str()).collect();
        categorias.sort_unstable();
        categorias.dedup();
        let categorias = opciones(categorias.into_iter().map(|c| (c, c)));
        let completados = logros_service::completados(&progresos);
        let total = progresos.len();
        let buscado = q.texto.to_lowercase();
        let (categoria, estado) = (q.filtro("categoria"), q.filtro("estado"));
        let filas = progresos
            .into_iter()
            .zip(1..)
            .filter(|(p, _)| categoria.is_empty() || p.def.categoria == categoria)
            .filter(|(p, _)| match estado {
                "completados" => p.completado,
                "progreso" => !p.completado && p.valor > 0,
                "pendientes" => !p.completado && p.valor <= 0,
                _ => true,
            })
            .filter(|(p, _)| {
                buscado.is_empty()
                    || p.def.nombre.to_lowercase().contains(&buscado)
                    || p.def.descripcion.to_lowercase().contains(&buscado)
            })
            .map(|(p, n)| {
                let avance = p.progreso().clamp(0.0, 1.0) * 100.0;
                let progreso = Celda::con_orden(format!("{avance:.0}%"), avance);
                let cuenta = p.texto_progreso();
                fila![n; p.completado, p.def.nombre, p.def.descripcion, p.def.categoria, cuenta,
                    progreso]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Listo", 70.),
                col("Logro", 220.),
                col("Descripción", 320.),
                col("Categoría", 130.).tr(),
                col("Avance", 110.),
                col("Progreso", 90.).num(),
            ],
            filas,
            tarjetas: vec![("Completados", format!("{completados} / {total}"))],
            filtros: vec![
                filtro(
                    q,
                    "estado",
                    "Estado",
                    opciones([
                        ("completados", "Completados"),
                        ("progreso", "En progreso"),
                        ("pendientes", "No completados"),
                    ]),
                ),
                filtro(q, "categoria", "Categoría", categorias),
                filtro(q, "camiseta", "Camiseta", camisetas(cx, q.id("camiseta"))?),
            ],
            buscable: true,
            ..Contenido::default()
        })
    }
}

// --- Récords ----------------------------------------------------------------

pub struct Records;

impl Modulo for Records {
    fn cargar(&self, cx: &mut Ctx, _: &Consulta) -> Res<Contenido> {
        let filas = records_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .zip(1..)
            .map(|(r, n)| fila![n; r.titulo, r.detalle])
            .collect();
        Ok(Contenido {
            columnas: vec![col("Récord", 320.), col("Detalle", 560.)],
            filas,
            acciones: vec![accion("abrir", "Abrir partido").fila()],
            ..Contenido::default()
        })
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
        _: &Valores,
    ) -> Res<Efecto> {
        if accion != "abrir" {
            return no_disponible();
        }
        let indice = usize::try_from(exige(id)? - 1).txt()?;
        let partido = records_service::listar(cx.db.conn())
            .txt()?
            .get(indice)
            .and_then(|r| r.partido_id)
            .ok_or_else(|| "Este récord no corresponde a un partido".to_string())?;
        Ok(Efecto {
            ir: Some((Module::Partidos, partido)),
            ..Efecto::default()
        })
    }
}

// --- Análisis ---------------------------------------------------------------

pub struct Analisis;

const SIN_PARTIDOS: &str = "Registra partidos para ver el análisis";

impl Modulo for Analisis {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Análisis", "Evolución", "Comparador", "Química"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        match q.pestana {
            1 => evolucion(cx, q),
            2 => comparador(cx, q),
            3 => quimica(cx),
            _ => basico(cx),
        }
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let jugadores = opciones(quimica_service::jugadores(cx.db.conn()).txt()?);
        if jugadores.len() < 2 {
            return Err("Para registrar una dupla necesitas al menos dos jugadores".into());
        }
        let d = match id {
            Some(id) => dupla(cx, id)?,
            None => Dupla {
                id: 0,
                jugador1_id: jugadores[0].0.parse().unwrap_or(0),
                jugador2_id: jugadores[1].0.parse().unwrap_or(0),
                jugador1: String::new(),
                jugador2: String::new(),
                partidos: 0,
                victorias: 0,
                goles: 0,
                asistencias: 0,
                comentario: String::new(),
            },
        };
        Ok(vec![
            campo("jugador1", "Primer jugador", d.jugador1_id).opcion(jugadores.clone()),
            campo("jugador2", "Segundo jugador", d.jugador2_id).opcion(jugadores),
            campo("partidos", "Partidos", d.partidos),
            campo("victorias", "Victorias", d.victorias),
            campo("goles", "Goles", d.goles),
            campo("asistencias", "Asistencias", d.asistencias),
            campo("comentario", "Comentario", &d.comentario).largo(),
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
                let d = Dupla {
                    id: id.unwrap_or(0),
                    jugador1_id: v.int("jugador1")?,
                    jugador2_id: v.int("jugador2")?,
                    jugador1: String::new(),
                    jugador2: String::new(),
                    partidos: v.int("partidos")?,
                    victorias: v.int("victorias")?,
                    goles: v.int("goles")?,
                    asistencias: v.int("asistencias")?,
                    comentario: v.s("comentario"),
                };
                if id.is_some() {
                    quimica_service::actualizar(conn, &d).txt()?;
                } else {
                    quimica_service::crear(conn, &d).txt()?;
                }
                hecho("Dupla guardada")
            }
            "eliminar" => {
                quimica_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

fn dupla(cx: &Ctx, id: i64) -> Res<Dupla> {
    quimica_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| "La dupla ya no existe".to_string())
}

fn promedios(p: &Promedios) -> [Bloque; 6] {
    [
        dato("Partidos", p.partidos),
        dato("Goles", dec(p.goles)),
        dato("Asistencias", dec(p.asistencias)),
        dato("Rendimiento", dec(p.rendimiento)),
        dato("Cansancio", dec(p.cansancio)),
        dato("Ánimo", dec(p.animo)),
    ]
}

#[allow(clippy::cast_precision_loss)]
fn basico(cx: &Ctx) -> Res<Contenido> {
    let Some(a) = analisis_service::basico(cx.db.conn()).txt()? else {
        return Ok(solo_bloques(vec![texto(SIN_PARTIDOS)]));
    };
    let mut bloques = vec![texto(a.mensaje), titulo("Últimos 5 partidos")];
    bloques.extend(promedios(&a.ultimos5));
    bloques.push(titulo("General"));
    bloques.extend(promedios(&a.general));
    bloques.push(titulo("Rachas"));
    bloques.push(dato("Mejor racha de victorias", a.mejor_racha_victorias));
    bloques.push(dato("Peor racha de derrotas", a.peor_racha_derrotas));
    bloques.push(titulo("Rendimiento de los últimos partidos"));
    bloques.push(Bloque::Linea(
        a.ultimos
            .iter()
            .rev()
            .map(|p| {
                let fecha = p.fecha_hora.get(..10).unwrap_or(&p.fecha_hora).to_string();
                (fecha, p.rendimiento as f64)
            })
            .collect(),
    ));
    Ok(solo_bloques(bloques))
}

fn evolucion(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let metricas = [Metrica::Goles, Metrica::Asistencias, Metrica::Rendimiento];
    let metrica = selector(
        q,
        "metrica",
        "Métrica",
        opciones(metricas.iter().map(|m| (m.label(), m.label()))),
    );
    let elegida = metricas
        .into_iter()
        .find(|m| m.label() == metrica.valor)
        .unwrap_or_default();
    let Some(e) = analisis_service::evolucion(cx.db.conn()).txt()? else {
        return Ok(Contenido {
            filtros: vec![metrica],
            ..solo_bloques(vec![texto(SIN_PARTIDOS)])
        });
    };
    let mes = |indice: usize| {
        e.meses.get(indice).map_or_else(
            || "—".to_string(),
            |m| format!("{} ({:.2})", m.etiqueta(), m.promedios.rendimiento),
        )
    };
    let comparar = |p: &Promedios| format!("{:.2} ({})", elegida.valor(p), p.partidos);
    let mut bloques = vec![
        Bloque::Linea(
            e.meses
                .iter()
                .map(|m| (m.corta(), elegida.valor(&m.promedios)))
                .collect(),
        ),
        dato("Mejor mes", mes(e.mejor_mes)),
        dato("Peor mes", mes(e.peor_mes)),
        dato("Inicio de año", comparar(&e.inicio_anio)),
        dato("Fin de año", comparar(&e.fin_anio)),
        dato("Meses fríos", comparar(&e.frios)),
        dato("Meses cálidos", comparar(&e.calidos)),
        titulo("Progreso total"),
        dato("Desde", &e.progreso.desde),
        dato("Hasta", &e.progreso.hasta),
    ];
    if let Some((goles, rendimiento)) = e.progreso.tendencia {
        bloques.push(dato("Cambio en goles", format!("{goles:+.2}")));
        bloques.push(dato("Cambio en rendimiento", format!("{rendimiento:+.2}")));
    }
    bloques.extend(promedios(&e.progreso.general));
    Ok(Contenido {
        filtros: vec![metrica],
        ..solo_bloques(bloques)
    })
}

fn comparador(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let conn = cx.db.conn();
    let tipo = selector(
        q,
        "tipo",
        "Comparar",
        opciones(TipoComparacion::ALL.iter().map(|t| (t.label(), t.label()))),
    );
    let elegido = TipoComparacion::ALL
        .into_iter()
        .find(|t| t.label() == tipo.valor)
        .unwrap_or_default();
    let lista = opciones(
        comparador_service::opciones(conn, elegido)
            .txt()?
            .into_iter()
            .map(|o| (o.id, o.nombre)),
    );
    let a = selector(q, "a", "Opción A", lista.clone());
    let mut b = selector(q, "b", "Opción B", lista);
    if a.valor == b.valor
        && let Some((otra, _)) = b.opciones.iter().find(|(id, _)| *id != a.valor)
    {
        b.valor = otra.clone();
    }
    let filas = match (a.valor.parse(), b.valor.parse()) {
        (Ok(a), Ok(b)) if a != b => comparador_service::comparar(conn, elegido, a, b)
            .txt()?
            .filas
            .into_iter()
            .zip(1..)
            .map(|(f, n)| {
                let mejor = match f.mejor {
                    Lado::A => "Opción A",
                    Lado::B => "Opción B",
                    Lado::Empate => "Empate",
                };
                fila![n; f.metrica, f.a, f.b, mejor]
            })
            .collect(),
        _ => Vec::new(),
    };
    Ok(Contenido {
        columnas: vec![
            col("Métrica", 220.).tr(),
            col("Opción A", 180.),
            col("Opción B", 180.),
            col("Mejor", 130.).tr(),
        ],
        filas,
        filtros: vec![tipo, a, b],
        ..Contenido::default()
    })
}

fn quimica(cx: &Ctx) -> Res<Contenido> {
    let conn = cx.db.conn();
    let mejor = analisis_service::mejor_combinacion(conn)
        .txt()?
        .map_or_else(
            || "—".to_string(),
            |d| format!("{} + {} ({:.0}%)", d.jugador_a, d.jugador_b, d.winrate()),
        );
    let filas = quimica_service::ordenar(quimica_service::listar(conn).txt()?)
        .into_iter()
        .map(|d| {
            let (victorias, aporte) = (d.winrate(), d.aporte());
            fila![d.id; d.jugador1, d.jugador2, d.partidos, d.victorias,
                Celda::con_orden(format!("{victorias:.0}%"), victorias), aporte, d.comentario]
        })
        .collect();
    Ok(Contenido {
        tarjetas: vec![("Mejor combinación", mejor)],
        columnas: vec![
            col("Primer jugador", 170.),
            col("Segundo jugador", 170.),
            col("Partidos", 90.).num(),
            col("Victorias", 90.).num(),
            col("% de victorias", 120.).num(),
            col("G+A por partido", 130.).num(),
            col("Comentario", 220.),
        ],
        filas,
        acciones: vec![CREAR, EDITAR, ELIMINAR],
        ..Contenido::default()
    })
}

// --- Entrenador -------------------------------------------------------------

pub struct Entrenador;

const NIVELES: [&str; 4] = ["Desactivado", "Bajo", "Medio", "Alto"];

impl Modulo for Entrenador {
    fn cargar(&self, cx: &mut Ctx, _: &Consulta) -> Res<Contenido> {
        let a = entrenador_service::analizar(cx.db.conn(), dates::today()).txt()?;
        let nivel = usize::try_from(a.nivel)
            .ok()
            .and_then(|n| NIVELES.get(n))
            .unwrap_or(&NIVELES[0]);
        let e = &a.estado;
        let (victoria, empate, derrota) = a.prediccion;
        let mut bloques = vec![titulo("Estado del jugador")];
        if e.partidos == 0 {
            bloques.push(texto(
                "Sin partidos cargados: el análisis usa valores neutros.",
            ));
        } else {
            bloques.extend([
                dato("Partidos analizados", e.partidos),
                dato("Rendimiento", format!("{:.1} / 10", e.rendimiento)),
                dato("Cansancio", format!("{:.1} / 10", e.cansancio)),
                dato("Ánimo", format!("{:.1} / 10", e.animo)),
                dato("Días de descanso", e.dias_descanso),
                dato("Partidos en 7 días", e.consecutivos),
                dato("Racha de derrotas", e.derrotas),
            ]);
        }
        bloques.extend([
            titulo("Predicción del próximo partido"),
            Bloque::Escala(
                vec![
                    ("Victoria".to_string(), victoria.round()),
                    ("Empate".to_string(), empate.round()),
                    ("Derrota".to_string(), derrota.round()),
                ],
                100.0,
            ),
            titulo("Táctica"),
            dato("Formación", a.formacion),
        ]);
        bloques.extend(a.tacticas.iter().map(|t| texto(format!("• {t}"))));
        bloques.push(titulo("Descanso"));
        bloques.push(dato(
            "Sugerido",
            format!("{} días ({})", a.descanso.0, a.descanso.1),
        ));
        bloques.extend(a.nota_descanso.map(texto));
        bloques.push(titulo("Puntos débiles"));
        if a.puntos_debiles.is_empty() {
            bloques.push(texto("No se detectaron puntos débiles."));
        }
        bloques.extend(a.puntos_debiles.iter().map(|p| texto(format!("• {p}"))));
        Ok(Contenido {
            tarjetas: vec![
                ("Riesgo de lesión", dec(e.riesgo)),
                ("Nivel de intervención", (*nivel).to_string()),
                (
                    "Consejos seguidos / ignorados",
                    format!("{} / {}", a.historial.0, a.historial.1),
                ),
            ],
            columnas: vec![
                col("Severidad", 130.).tr(),
                col("Área", 130.).tr(),
                col("Consejo", 620.),
            ],
            filas: a
                .consejos
                .iter()
                .zip(0..)
                .map(|(c, n)| fila![n; c.severidad.label(), c.area, c.texto])
                .collect(),
            acciones: vec![
                accion("nivel", "Cambiar nivel"),
                accion("seguir", "Marcar como seguido").fila(),
                accion("ignorar", "Marcar como ignorado").fila(),
            ],
            ..solo_bloques(bloques)
        })
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
        _: &Valores,
    ) -> Res<Efecto> {
        let conn = cx.db.conn();
        match accion {
            "nivel" => {
                entrenador_service::ciclar_nivel(conn).txt()?;
                hecho("Nivel de intervención actualizado")
            }
            "seguir" | "ignorar" => {
                let indice = usize::try_from(exige(id)?).txt()?;
                let consejos = entrenador_service::analizar(conn, dates::today())
                    .txt()?
                    .consejos;
                let elegido = consejos
                    .get(indice..=indice)
                    .ok_or_else(|| "El consejo ya no existe".to_string())?;
                entrenador_service::registrar(conn, elegido, accion == "seguir").txt()?;
                hecho("Consejo registrado")
            }
            _ => no_disponible(),
        }
    }
}
