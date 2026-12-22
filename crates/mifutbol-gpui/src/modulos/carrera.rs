//! Carrera futbolística y progresión.

use mifutbol_core::domain::progresion::{PlanEntrenamiento, ProgresionFila};
use mifutbol_core::domain::{CarreraIdentidad, dates};
use mifutbol_core::services::{carrera_service, progresion_service};

use super::partidos::lista_partidos;
use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Modulo, Res, Valores, accion, campo, celda_fecha_hora, col, dato, efecto, exige, fila, filtro,
    hecho, no_disponible, opcional, opciones, solo_bloques, texto, titulo,
};

// --- Carrera ----------------------------------------------------------------

pub struct Carrera;

const IDENTIDAD: Accion = accion("identidad", "Editar ficha").form();
const NARRAR: Accion = accion("narrar", "Generar resumen");
/// Pestaña del resumen narrativo.
const NARRATIVO: usize = 6;

impl Modulo for Carrera {
    fn pestanas(&self) -> &'static [&'static str] {
        &[
            "Resumen",
            "Ficha",
            "Hitos",
            "Línea de tiempo",
            "Salón de la fama",
            "Hoy en tu historia",
            "Resumen narrativo",
        ]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        match q.pestana {
            1 => ficha(cx),
            2 => hitos(cx),
            3 => linea_de_tiempo(cx, q),
            4 => salon(cx),
            5 => {
                let partidos = carrera_service::retro(cx.db.conn()).txt()?;
                Ok(partidos_destacados(partidos))
            }
            NARRATIVO => narrativos(cx),
            _ => resumen(cx),
        }
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        if q.pestana != NARRATIVO {
            return Ok(Vec::new());
        }
        Ok(carrera_service::narrativos(cx.db.conn())
            .txt()?
            .into_iter()
            .filter(|n| n.id == id)
            .flat_map(|n| [titulo(mostrar(&n.fecha)), texto(n.resumen)])
            .collect())
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        let conn = cx.db.conn();
        if accion == "identidad" {
            let i = carrera_service::identidad(conn).txt()?;
            let mut pies = vec![(String::new(), "Sin definir".to_string())];
            pies.extend(opciones(
                ["Derecho", "Izquierdo", "Ambidiestro"].map(|p| (p, p)),
            ));
            // El núcleo acepta cualquier mayúscula; el selector necesita la suya.
            let pie = pies
                .iter()
                .find(|(valor, _)| valor.eq_ignore_ascii_case(i.pie_habil.trim()))
                .map_or_else(String::new, |(valor, _)| valor.clone());
            return Ok(vec![
                campo("nombre", "Nombre", &i.nombre),
                campo("edad", "Edad", i.edad),
                campo("pie", "Pie hábil", pie).opcion(pies),
                campo("posiciones", "Posiciones", &i.posiciones),
                campo("altura", "Altura (cm)", opcional(i.altura_cm)),
                campo("peso", "Peso (kg)", opcional(i.peso_kg)),
                campo("dorsal", "Dorsal favorito", i.dorsal_favorito),
                campo("estilo", "Estilo de juego", &i.estilo),
                campo("objetivos", "Objetivos", &i.objetivos).largo(),
                campo("historia", "Historia", &i.historia).largo(),
            ]);
        }
        let partidos = lista_partidos(cx)?;
        if partidos.is_empty() {
            return Err("Registra un partido antes de crear un hito".into());
        }
        let (partido, tipo, nota) = match id {
            Some(id) => {
                let h = carrera_service::hito(conn, id).txt()?;
                (h.partido_id.to_string(), h.tipo_hito, h.nota)
            }
            None => (partidos[0].0.clone(), String::new(), String::new()),
        };
        Ok(vec![
            campo("partido", "Partido", partido).opcion(partidos),
            campo("tipo", "Tipo de hito", tipo).ayuda("Ejemplo: primer gol, debut, título"),
            campo("nota", "Nota", nota).largo(),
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
        match accion {
            "narrar" => {
                let resumen = carrera_service::generar_narrativo(conn).txt()?;
                Ok(efecto("Resumen guardado").bloques(vec![texto(resumen)]))
            }
            "eliminar" if q.pestana == NARRATIVO => {
                carrera_service::eliminar_narrativo(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            "identidad" => {
                carrera_service::guardar_identidad(
                    conn,
                    &CarreraIdentidad {
                        nombre: v.s("nombre"),
                        edad: v.int("edad")?,
                        pie_habil: v.s("pie"),
                        posiciones: v.s("posiciones"),
                        altura_cm: v.dec_opc("altura")?,
                        peso_kg: v.dec_opc("peso")?,
                        estilo: v.s("estilo"),
                        dorsal_favorito: v.int("dorsal")?,
                        objetivos: v.s("objetivos"),
                        historia: v.s("historia"),
                    },
                )
                .txt()?;
                hecho("Ficha guardada")
            }
            "crear" | "editar" => {
                let (partido, tipo, nota) = (v.int("partido")?, v.txt("tipo"), v.txt("nota"));
                match id {
                    Some(id) => {
                        carrera_service::actualizar_hito(conn, id, partido, tipo, nota).txt()?;
                    }
                    None => {
                        carrera_service::crear_hito(conn, partido, tipo, nota).txt()?;
                    }
                }
                hecho("Hito guardado")
            }
            "eliminar" => {
                carrera_service::eliminar_hito(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

/// Fecha guardada como texto; lo que no es fecha queda como está.
fn mostrar(fecha: &str) -> String {
    dates::parse_datetime(fecha)
        .map_or_else(|| fecha.to_string(), |f| dates::display_date(f.date()))
}

fn narrativos(cx: &Ctx) -> Res<Contenido> {
    let filas = carrera_service::narrativos(cx.db.conn())
        .txt()?
        .into_iter()
        .map(|n| {
            let periodo = format!("{} – {}", mostrar(&n.inicio), mostrar(&n.fin));
            fila![n.id; mostrar(&n.fecha), periodo, n.perfil, n.resumen]
        })
        .collect();
    Ok(Contenido {
        columnas: vec![
            col("Fecha", 120.),
            col("Período", 220.),
            col("Perfil", 120.),
            col("Resumen", 560.),
        ],
        filas,
        acciones: vec![NARRAR, ELIMINAR],
        ficha: true,
        ..Contenido::default()
    })
}

fn resumen(cx: &Ctx) -> Res<Contenido> {
    let conn = cx.db.conn();
    let r = carrera_service::resumen(conn).txt()?;
    let perfil = carrera_service::perfil(conn).txt()?;
    let mut bloques = vec![
        dato(
            "Rendimiento promedio",
            format!("{:.2}", r.rendimiento_promedio),
        ),
        dato("Mejor año", r.mejor_anio.as_deref().unwrap_or("—")),
        dato("Mejor racha", r.mejor_racha),
        dato("Temporadas", r.temporadas),
        titulo("Perfil dinámico"),
        dato("Perfil", perfil.etiqueta),
        dato(
            "Cambio en rendimiento",
            format!("{:+.2}", perfil.delta_rendimiento),
        ),
        dato("Goles recientes", perfil.goles_recientes),
        dato("Goles previos", perfil.goles_previos),
        titulo("Insignias"),
    ];
    for b in r.badges {
        let marca = if b.obtenido { "✓" } else { "○" };
        bloques.push(texto(format!("{marca} {}: {}", b.nombre, b.descripcion)));
    }
    Ok(Contenido {
        tarjetas: vec![
            ("Partidos", r.partidos.to_string()),
            ("Goles", r.goles.to_string()),
            ("Asistencias", r.asistencias.to_string()),
            (
                "V / E / D",
                format!("{} / {} / {}", r.victorias, r.empates, r.derrotas),
            ),
            ("Títulos / podios", format!("{} / {}", r.titulos, r.podios)),
        ],
        ..solo_bloques(bloques)
    })
}

fn ficha(cx: &Ctx) -> Res<Contenido> {
    let i = carrera_service::identidad(cx.db.conn()).txt()?;
    let o_guion = |texto: String| {
        if texto.trim().is_empty() {
            "—".to_string()
        } else {
            texto
        }
    };
    let medida = |valor: Option<f64>| opcional(valor.map(|v| format!("{v:.1}")));
    Ok(Contenido {
        acciones: vec![IDENTIDAD],
        ..solo_bloques(
            [
                ("Nombre", i.nombre),
                ("Edad", i.edad.to_string()),
                ("Pie hábil", i.pie_habil),
                ("Posiciones", i.posiciones),
                ("Altura (cm)", medida(i.altura_cm)),
                ("Peso (kg)", medida(i.peso_kg)),
                ("Dorsal favorito", i.dorsal_favorito.to_string()),
                ("Estilo de juego", i.estilo),
                ("Objetivos", i.objetivos),
                ("Historia", i.historia),
            ]
            .into_iter()
            .map(|(etiqueta, valor)| dato(etiqueta, o_guion(valor)))
            .collect(),
        )
    })
}

fn hitos(cx: &Ctx) -> Res<Contenido> {
    let filas = carrera_service::hitos(cx.db.conn())
        .txt()?
        .into_iter()
        .map(|h| fila![h.id; celda_fecha_hora(h.fecha), h.tipo_hito, h.rival, h.nota])
        .collect();
    Ok(Contenido {
        columnas: vec![
            col("Fecha", 140.),
            col("Hito", 220.),
            col("Rival", 180.),
            col("Nota", 320.),
        ],
        filas,
        acciones: vec![CREAR, EDITAR, ELIMINAR],
        ..Contenido::default()
    })
}

fn linea_de_tiempo(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let eventos = carrera_service::timeline(cx.db.conn()).txt()?;
    let mut categorias: Vec<&str> = eventos.iter().map(|e| e.categoria.as_str()).collect();
    categorias.sort_unstable();
    categorias.dedup();
    let categorias = opciones(categorias.into_iter().map(|c| (c, c)));
    let elegida = q.filtro("categoria");
    Ok(Contenido {
        columnas: vec![
            col("Fecha", 140.),
            col("Categoría", 150.).tr(),
            col("Evento", 560.),
        ],
        filas: eventos
            .into_iter()
            .zip(1..)
            .filter(|(e, _)| elegida.is_empty() || e.categoria == elegida)
            .map(|(e, n)| fila![n; celda_fecha_hora(e.fecha), e.categoria, e.descripcion])
            .collect(),
        filtros: vec![filtro(q, "categoria", "Categoría", categorias)],
        ..Contenido::default()
    })
}

fn salon(cx: &Ctx) -> Res<Contenido> {
    let hall = carrera_service::hall_of_fame(cx.db.conn()).txt()?;
    Ok(Contenido {
        tarjetas: vec![
            ("Mejor racha", hall.mejor_racha.to_string()),
            (
                "Racha actual",
                hall.racha_actual
                    .map_or_else(|| "—".to_string(), |(tipo, n)| format!("{n} · {tipo}")),
            ),
        ],
        ..partidos_destacados(hall.partidos)
    })
}

fn partidos_destacados(partidos: Vec<mifutbol_core::domain::models::HallPartido>) -> Contenido {
    Contenido {
        columnas: vec![
            col("Fecha", 140.),
            col("Rival", 220.),
            col("Goles", 90.).num(),
            col("Asistencias", 110.).num(),
            col("Rendimiento", 120.).num(),
        ],
        filas: partidos
            .into_iter()
            .map(|p| {
                fila![p.id; celda_fecha_hora(p.fecha), p.rival, p.goles, p.asistencias, p.rendimiento]
            })
            .collect(),
        ..Contenido::default()
    }
}

// --- Progresión -------------------------------------------------------------

pub struct Progresion;

const ATRIBUTOS: [(&str, &str); 5] = [
    ("ataque", "Ataque"),
    ("defensa", "Defensa"),
    ("resistencia", "Resistencia"),
    ("velocidad", "Velocidad"),
    ("tecnica", "Técnica"),
];

impl Modulo for Progresion {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Progresión", "Planes"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        if q.pestana == 1 {
            let filas = progresion_service::planes(conn)
                .txt()?
                .into_iter()
                .map(|p| {
                    fila![p.id; p.nombre, p.duracion_semanas, p.sesiones_por_semana, p.descripcion]
                })
                .collect();
            return Ok(Contenido {
                columnas: vec![
                    col("Nombre", 220.),
                    col("Semanas", 90.).num(),
                    col("Sesiones por semana", 160.).num(),
                    col("Descripción", 360.),
                ],
                filas,
                acciones: vec![CREAR, EDITAR, ELIMINAR],
                ..Contenido::default()
            });
        }
        let jugadores = opciones(progresion_service::jugadores(conn).txt()?);
        let elegido = q.id("jugador");
        let registros: Vec<ProgresionFila> = progresion_service::listar(conn)
            .txt()?
            .into_iter()
            .filter(|f| elegido.is_none_or(|id| f.jugador_id == id))
            .collect();
        let mut bloques = Vec::new();
        if elegido.is_some() && registros.len() > 1 {
            let mut serie: Vec<(i64, f64)> =
                registros.iter().map(|f| (f.semana, f.promedio())).collect();
            serie.sort_by_key(|(semana, _)| *semana);
            bloques.push(titulo("Promedio por semana"));
            bloques.push(Bloque::Linea(
                serie
                    .into_iter()
                    .map(|(semana, promedio)| (semana.to_string(), promedio))
                    .collect(),
            ));
        }
        Ok(Contenido {
            columnas: vec![
                col("Jugador", 180.),
                col("Plan", 170.),
                col("Semana", 80.).num(),
                col("Ataque", 80.).num(),
                col("Defensa", 80.).num(),
                col("Resistencia", 100.).num(),
                col("Velocidad", 90.).num(),
                col("Técnica", 80.).num(),
                col("Promedio", 90.).num(),
            ],
            filas: registros
                .into_iter()
                .map(|f| {
                    let promedio = f.promedio();
                    fila![f.id; f.jugador, f.plan, f.semana, f.ataque, f.defensa, f.resistencia,
                        f.velocidad, f.tecnica, promedio]
                })
                .collect(),
            bloques,
            filtros: vec![filtro(q, "jugador", "Jugador", jugadores)],
            acciones: vec![CREAR, EDITAR, ELIMINAR],
            ..Contenido::default()
        })
    }

    fn formulario(&self, cx: &mut Ctx, q: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let conn = cx.db.conn();
        let planes = progresion_service::planes(conn).txt()?;
        if q.pestana == 1 {
            let p = planes
                .into_iter()
                .find(|p| Some(p.id) == id)
                .unwrap_or_else(|| PlanEntrenamiento {
                    id: 0,
                    nombre: String::new(),
                    descripcion: String::new(),
                    duracion_semanas: 4,
                    sesiones_por_semana: 3,
                });
            return Ok(vec![
                campo("nombre", "Nombre", &p.nombre),
                campo("semanas", "Semanas", p.duracion_semanas),
                campo("sesiones", "Sesiones por semana", p.sesiones_por_semana),
                campo("descripcion", "Descripción", &p.descripcion).largo(),
            ]);
        }
        let jugadores = opciones(progresion_service::jugadores(conn).txt()?);
        if jugadores.is_empty() {
            return Err("Carga jugadores en Equipos antes de registrar su progresión".into());
        }
        let f = progresion_service::listar(conn)
            .txt()?
            .into_iter()
            .find(|f| Some(f.id) == id)
            .unwrap_or_else(|| ProgresionFila {
                id: 0,
                jugador_id: jugadores[0].0.parse().unwrap_or(0),
                jugador: String::new(),
                plan_id: None,
                plan: String::new(),
                semana: 1,
                ataque: 50,
                defensa: 50,
                resistencia: 50,
                velocidad: 50,
                tecnica: 50,
            });
        let mut lista_planes = vec![(String::new(), "Sin plan".to_string())];
        lista_planes.extend(opciones(planes.into_iter().map(|p| (p.id, p.nombre))));
        let mut campos = vec![
            campo("jugador", "Jugador", f.jugador_id).opcion(jugadores),
            campo("plan", "Plan", opcional(f.plan_id)).opcion(lista_planes),
            campo("semana", "Semana", f.semana),
        ];
        let valores = [f.ataque, f.defensa, f.resistencia, f.velocidad, f.tecnica];
        campos.extend(
            ATRIBUTOS
                .into_iter()
                .zip(valores)
                .map(|((clave, etiqueta), valor)| campo(clave, etiqueta, valor).ayuda("0 a 100")),
        );
        Ok(campos)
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
            (1, "crear" | "editar") => {
                let plan = PlanEntrenamiento {
                    id: id.unwrap_or(0),
                    nombre: v.s("nombre"),
                    descripcion: v.s("descripcion"),
                    duracion_semanas: v.int("semanas")?,
                    sesiones_por_semana: v.int("sesiones")?,
                };
                if id.is_some() {
                    progresion_service::actualizar_plan(conn, &plan).txt()?;
                } else {
                    progresion_service::crear_plan(conn, &plan).txt()?;
                }
                hecho("Plan guardado")
            }
            (1, "eliminar") => {
                progresion_service::eliminar_plan(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            (0, "crear" | "editar") => {
                let f = ProgresionFila {
                    id: id.unwrap_or(0),
                    jugador_id: v.int("jugador")?,
                    jugador: String::new(),
                    plan_id: v.int_opc("plan")?,
                    plan: String::new(),
                    semana: v.int("semana")?,
                    ataque: v.int("ataque")?,
                    defensa: v.int("defensa")?,
                    resistencia: v.int("resistencia")?,
                    velocidad: v.int("velocidad")?,
                    tecnica: v.int("tecnica")?,
                };
                if id.is_some() {
                    progresion_service::actualizar(conn, &f).txt()?;
                } else {
                    progresion_service::crear(conn, &f).txt()?;
                }
                hecho("Progresión guardada")
            }
            (0, "eliminar") => {
                progresion_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}
