//! Partidos: listado con filtros, alta y edición completas, favoritos y clima.

use mifutbol_core::db::estadisticas_repo;
use mifutbol_core::db::helpers::Page;
use mifutbol_core::domain::dates::Date;
use mifutbol_core::domain::{
    Atajaste, BotinFilter, CamisetaFilter, CanchaFilter, Clima, DolorFisico, EstadoCancha,
    EstadoFiltro, FormatoPartido, FranjaHoraria, Partido, PartidoFilter, Resultado, Tarjeta,
    TipoPartido, dates,
};
use mifutbol_core::services::{
    botin_service, camiseta_service, cancha_service, clima_service, entrenador_service,
    financiamiento_service, logros_service, notificacion_service, partido_service, ultimos_service,
};

use super::{
    Accion, Bloque, CREAR, Campo, Celda, Consulta, Contenido, Ctx, EDITAR, Efecto, EnTexto, Fila,
    Modulo, Opciones, Res, Valores, accion, campo, celda_fecha_hora, col, dato, efecto, epoca,
    exige, fila, filtro, hecho, hecho_con, importe, no_disponible, opcional, opciones, texto,
    titulo,
};
use crate::modulos::sistema::procesar_clima;

pub struct Partidos;

const FAVORITO: Accion = accion("favorito", "Favorito").fila();
const CLIMA: Accion = accion("clima", "Obtener clima").red();
const ELIMINAR: Accion = accion("eliminar", "Eliminar")
    .fila()
    .confirmar("¿Eliminar el partido y su gasto de alquiler asociado?");
const ELIMINAR_SIN_GASTO: Accion = accion("eliminar_sin_gasto", "Eliminar y conservar gasto")
    .fila()
    .confirmar("¿Eliminar el partido y conservar su gasto en Financiamiento?");

/// Tipos de partido con marcador, rival y arbitraje.
const COMPETITIVO: &[&str] = &["1", "2"];

fn canchas(cx: &Ctx, incluir: Option<i64>) -> Res<Opciones> {
    let filtro = CanchaFilter {
        estado: EstadoFiltro::Todas,
        ..CanchaFilter::default()
    };
    Ok(opciones(
        cancha_service::listar(cx.db.conn(), &filtro)
            .txt()?
            .into_iter()
            .filter(|cancha| cancha.activa || incluir == Some(cancha.id))
            .map(|cancha| (cancha.id, cancha.nombre)),
    ))
}

pub(super) fn camisetas(cx: &Ctx, incluir: Option<i64>) -> Res<Opciones> {
    let filtro = CamisetaFilter {
        estado: EstadoFiltro::Todas,
        ..CamisetaFilter::default()
    };
    Ok(opciones(
        camiseta_service::listar(cx.db.conn(), &filtro)
            .txt()?
            .into_iter()
            .filter(|camiseta| camiseta.activa || incluir == Some(camiseta.id))
            .map(|camiseta| (camiseta.id, camiseta.nombre)),
    ))
}

/// Partidos como opciones `fecha · rival`, del más nuevo al más viejo.
pub(super) fn lista_partidos(cx: &Ctx) -> Res<Opciones> {
    Ok(opciones(
        partido_service::listar(cx.db.conn(), &PartidoFilter::default(), Page::ALL)
            .txt()?
            .into_iter()
            .map(|partido| {
                let fecha = dates::display_datetime(partido.fecha_hora);
                (partido.id, format!("{fecha} · {}", partido.rival))
            }),
    ))
}

/// Primer día del mes elegido (`AAAA-MM`).
fn mes(texto: &str) -> Option<Date> {
    dates::parse_date(&format!("{texto}-01"))
}

/// Meses con partidos, del más nuevo al más viejo.
fn meses(cx: &Ctx) -> Res<Opciones> {
    Ok(estadisticas_repo::por_mes(cx.db.conn())
        .txt()?
        .into_iter()
        .rev()
        .filter_map(|m| {
            let etiqueta = mes(&m.clave)?.strftime("%m/%Y").to_string();
            Some((m.clave, etiqueta))
        })
        .collect())
}

fn minimos() -> Opciones {
    opciones([
        (1, "1 o más"),
        (2, "2 o más"),
        (3, "3 o más"),
        (5, "5 o más"),
    ])
}

fn filtro_de(q: &Consulta) -> PartidoFilter {
    PartidoFilter {
        texto: q.texto.clone(),
        cancha_id: q.id("cancha"),
        camiseta_id: q.id("camiseta"),
        resultado: q.id("resultado").and_then(|c| Resultado::from_i64(c).ok()),
        tipo_partido: q.id("tipo").and_then(|c| TipoPartido::from_i64(c).ok()),
        desde: mes(q.filtro("desde")),
        hasta: mes(q.filtro("hasta")).map(Date::last_of_month),
        goles_min: q.id("goles").unwrap_or(0),
        asistencias_min: q.id("asistencias").unwrap_or(0),
        favorito: q.filtro("favorito") == "1",
        ..PartidoFilter::default()
    }
}

/// Registra logros nuevos y avisa de cada uno.
pub(super) fn evaluar_logros(cx: &Ctx) -> Res<()> {
    let progresos = logros_service::listar(cx.db.conn(), None).txt()?;
    let nuevos = logros_service::registrar_nuevos(cx.db.conn(), &progresos).txt()?;
    notificacion_service::notificar_logros(cx.db.conn(), &nuevos).txt()
}

fn aviso_del_entrenador(cx: &Ctx) -> Vec<Bloque> {
    match entrenador_service::alerta_antes_partido(cx.db.conn(), dates::today(), epoca()) {
        Ok(Some(aviso)) => aviso.lines().map(texto).collect(),
        _ => Vec::new(),
    }
}

impl Modulo for Partidos {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Partidos", "Últimos"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 1 {
            return ultimos(cx);
        }
        let filtros = filtro_de(q);
        let resumen = partido_service::resumen(cx.db.conn(), &filtros).txt()?;
        let filas = partido_service::listar(cx.db.conn(), &filtros, Page::ALL).txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Fecha", 140.),
                col("Cancha", 160.),
                col("Rival", 150.),
                col("Resultado", 100.).tr(),
                col("Goles", 70.).num(),
                col("Asistencias", 100.).num(),
                col("Camiseta", 130.),
                col("Tipo", 110.).tr(),
                col("Precio", 110.).num(),
                col("★", 50.),
            ],
            filas: filas
                .into_iter()
                .map(|p| {
                    fila![p.id; celda_fecha_hora(p.fecha_hora), p.cancha, p.rival,
                        p.resultado.label(), p.goles, p.asistencias, p.camiseta,
                        p.tipo_partido.label(), p.precio,
                        Celda::con_orden(if p.favorito { "★" } else { "" }, u8::from(p.favorito))]
                })
                .collect(),
            tarjetas: vec![
                ("Partidos", resumen.total.to_string()),
                ("Goles", resumen.goles.to_string()),
                ("Asistencias", resumen.asistencias.to_string()),
                (
                    "V / E / D",
                    format!(
                        "{} / {} / {}",
                        resumen.victorias, resumen.empates, resumen.derrotas
                    ),
                ),
            ],
            filtros: vec![
                filtro(q, "cancha", "Cancha", canchas(cx, q.id("cancha"))?),
                filtro(q, "camiseta", "Camiseta", camisetas(cx, q.id("camiseta"))?),
                filtro(
                    q,
                    "resultado",
                    "Resultado",
                    opciones(Resultado::ALL.iter().map(|r| (r.as_i64(), r.label()))),
                ),
                filtro(
                    q,
                    "tipo",
                    "Tipo",
                    opciones(TipoPartido::ALL.iter().map(|t| (t.as_i64(), t.label()))),
                ),
                filtro(q, "desde", "Desde", meses(cx)?),
                filtro(q, "hasta", "Hasta", meses(cx)?),
                filtro(q, "goles", "Goles", minimos()),
                filtro(q, "asistencias", "Asistencias", minimos()),
                filtro(
                    q,
                    "favorito",
                    "Favoritos",
                    opciones([(1, "Solo favoritos")]),
                ),
            ],
            acciones: vec![CREAR, CLIMA, FAVORITO, EDITAR, ELIMINAR, ELIMINAR_SIN_GASTO],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let p = partido_service::obtener(cx.db.conn(), id).txt()?;
        Ok(ficha(cx, &p))
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        _: &Consulta,
        accion: &str,
        id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        let p = match (accion, id) {
            ("crear", _) => {
                verificar_prerrequisitos(cx)?;
                let predeterminado = cx.db.settings().txt()?.botin_predeterminado;
                Partido {
                    botin_id: (predeterminado > 0).then_some(predeterminado),
                    ..partido_vacio()
                }
            }
            ("editar", Some(id)) => partido_service::obtener(cx.db.conn(), id).txt()?,
            _ => return no_disponible(),
        };
        campos(cx, &p)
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
                let mut partido = leer(partido_vacio(), v)?;
                partido_service::crear(cx.db.conn_mut(), &mut partido).txt()?;
                evaluar_logros(cx)?;
                Ok(efecto("Partido creado").bloques(aviso_del_entrenador(cx)))
            }
            "editar" => {
                let actual = partido_service::obtener(cx.db.conn(), exige(id)?).txt()?;
                let mut partido = leer(actual, v)?;
                partido_service::actualizar(cx.db.conn_mut(), &mut partido).txt()?;
                evaluar_logros(cx)?;
                hecho("Partido actualizado")
            }
            "favorito" => {
                let marcado = partido_service::alternar_favorito(cx.db.conn(), exige(id)?).txt()?;
                hecho(if marcado {
                    "Marcado como favorito"
                } else {
                    "Quitado de favoritos"
                })
            }
            "eliminar" => {
                partido_service::eliminar(cx.db.conn_mut(), exige(id)?).txt()?;
                hecho("Partido eliminado")
            }
            "eliminar_sin_gasto" => {
                let id = exige(id)?;
                desvincular_gastos(cx, id)?;
                partido_service::eliminar(cx.db.conn_mut(), id).txt()?;
                hecho("Partido eliminado; el gasto se conservó")
            }
            "clima" => {
                let encolados = clima_service::encolar_sin_clima(cx.db.conn()).txt()?;
                let completados = procesar_clima(cx, 50)?;
                if encolados == 0 && completados == 0 {
                    return hecho(
                        "Sin partidos para completar: faltan coordenadas en la cancha o ya tienen clima",
                    );
                }
                hecho_con("Clima completado", "Partidos", completados)
            }
            _ => no_disponible(),
        }
    }
}

/// Regla R1: sin cancha y camiseta activas no se puede cargar un partido.
fn verificar_prerrequisitos(cx: &Ctx) -> Res<()> {
    if canchas(cx, None)?.is_empty() || camisetas(cx, None)?.is_empty() {
        return Err(
            "Para crear un partido necesitas al menos una cancha y una camiseta activas"
                .to_string(),
        );
    }
    Ok(())
}

fn desvincular_gastos(cx: &Ctx, partido_id: i64) -> Res<()> {
    let transacciones = financiamiento_service::listar(cx.db.conn(), &Default::default()).txt()?;
    for mut gasto in transacciones
        .into_iter()
        .filter(|gasto| gasto.partido_id == Some(partido_id))
    {
        gasto.partido_id = None;
        financiamiento_service::actualizar(cx.db.conn(), &gasto).txt()?;
    }
    Ok(())
}

fn ultimos(cx: &Ctx) -> Res<Contenido> {
    let filas: Vec<Fila> = ultimos_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .zip(1..)
        .map(|(item, orden)| match item.partido {
            Some(p) => fila![orden; item.etiqueta, celda_fecha_hora(p.fecha_hora), p.rival,
                p.resultado.label(), p.goles, p.asistencias, item.hace],
            None => fila![orden; item.etiqueta, "—", "", "", "", "", ""],
        })
        .collect();
    Ok(Contenido {
        columnas: vec![
            col("Evento", 190.).tr(),
            col("Fecha", 140.),
            col("Rival", 170.),
            col("Resultado", 100.).tr(),
            col("Goles", 70.).num(),
            col("Asistencias", 100.).num(),
            col("Hace", 240.),
        ],
        filas,
        ..Contenido::default()
    })
}

fn ficha(cx: &Ctx, p: &Partido) -> Vec<Bloque> {
    let mut bloques = vec![
        titulo(dates::display_datetime(p.fecha_hora)),
        dato("Resultado", p.resultado.label()),
    ];
    if p.goles_equipo >= 0 && p.goles_rival >= 0 {
        bloques.push(dato(
            "Marcador",
            format!("{} - {}", p.goles_equipo, p.goles_rival),
        ));
    }
    bloques.extend([
        dato("Tipo", p.tipo_partido.label()),
        dato("Formato", p.formato_partido.label()),
        dato("Goles", p.goles),
        dato("Asistencias", p.asistencias),
        dato("Minutos", p.minutos_jugados),
        dato("Precio", p.precio.display_ars()),
        titulo("Rendimiento"),
        Bloque::Escala(
            [
                ("Rendimiento", p.rendimiento_general),
                ("Cansancio", p.cansancio),
                ("Ánimo", p.estado_animo),
                ("Intensidad", p.intensidad),
                ("Técnico", p.rating_tecnico),
                ("Físico", p.rating_fisico),
                ("Mental", p.rating_mental),
            ]
            .into_iter()
            .filter_map(|(nombre, valor)| {
                i32::try_from(valor)
                    .ok()
                    .map(|valor| (nombre.to_string(), f64::from(valor)))
            })
            .collect(),
            10.0,
        ),
        titulo("Contexto"),
        dato("Franja", p.dia.label()),
        dato("Clima", p.clima.label()),
    ]);
    if let Some(grados) = p.temperatura_c {
        bloques.push(dato("Temperatura", format!("{grados:.1} °C")));
    }
    bloques.push(dato("Estado de cancha", p.estado_cancha.label()));
    bloques.push(dato("Arbitraje", &p.arbitraje));
    bloques.push(dato("Tarjeta", p.tarjeta.label()));
    if let Some(botin) = p
        .botin_id
        .and_then(|id| botin_service::obtener(cx.db.conn(), id).ok())
    {
        bloques.push(dato("Botín", botin.nombre));
    }
    let tags = p.tags.join(", ");
    for (etiqueta, contenido) in [
        ("Posición", &p.posicion_jugada),
        ("Etiquetas", &tags),
        ("Eventos clave", &p.eventos_clave),
        ("Detalle de goles", &p.goles_detalle),
        ("Detalle de asistencias", &p.asistencias_detalle),
        ("Lo mejor", &p.lo_mejor),
        ("Qué mejorar", &p.que_mejorar),
        ("Comentario", &p.comentario_personal),
    ] {
        if !contenido.trim().is_empty() {
            bloques.push(dato(etiqueta, contenido));
        }
    }
    bloques
}

fn partido_vacio() -> Partido {
    Partido {
        id: 0,
        cancha_id: 0,
        camiseta_id: 0,
        botin_id: None,
        fecha_hora: dates::now_local(),
        mes_anio: String::new(),
        goles: 0,
        asistencias: 0,
        resultado: Resultado::NoAplica,
        rendimiento_general: 5,
        cansancio: 5,
        estado_animo: 5,
        comentario_personal: String::new(),
        clima: Clima::Despejado,
        dia: FranjaHoraria::NoDefinida,
        precio: mifutbol_core::domain::Cents::ZERO,
        tipo_partido: TipoPartido::Amistoso,
        rival_nombre: String::new(),
        tipo_rival: String::new(),
        posicion_jugada: String::new(),
        minutos_jugados: 60,
        intensidad: 5,
        condicion_cancha: String::new(),
        arbitraje: String::new(),
        eventos_clave: String::new(),
        rating_tecnico: 5,
        rating_fisico: 5,
        rating_mental: 5,
        estado_cancha: EstadoCancha::NoDefinido,
        goles_equipo: -1,
        goles_rival: -1,
        formato_partido: FormatoPartido::F5,
        tarjeta: Tarjeta::No,
        goles_en_contra: 0,
        dolor_fisico: DolorFisico::Ninguna,
        temperatura_c: None,
        arbitraje_score: 0,
        lo_mejor: String::new(),
        que_mejorar: String::new(),
        tags: Vec::new(),
        goles_detalle: String::new(),
        asistencias_detalle: String::new(),
        atajaste_todo_el_partido: Atajaste::NoEspecificado,
        diferencia_gol: 0,
        favorito: false,
    }
}

fn marcador(valor: i64) -> String {
    opcional((valor >= 0).then_some(valor))
}

fn campos(cx: &Ctx, p: &Partido) -> Res<Vec<Campo>> {
    let nuevo = p.id == 0;
    let lista_canchas = canchas(cx, Some(p.cancha_id))?;
    let lista_camisetas = camisetas(cx, Some(p.camiseta_id))?;
    let primera = |lista: &Opciones, actual: i64| {
        if nuevo {
            lista.first().map_or_else(String::new, |(id, _)| id.clone())
        } else {
            actual.to_string()
        }
    };
    let cancha = primera(&lista_canchas, p.cancha_id);
    let camiseta = primera(&lista_camisetas, p.camiseta_id);
    let mut botines = vec![(String::new(), "Sin botín".to_string())];
    botines.extend(opciones(
        botin_service::listar(
            cx.db.conn(),
            &BotinFilter {
                estado: EstadoFiltro::Todas,
                ..BotinFilter::default()
            },
        )
        .txt()?
        .into_iter()
        .filter(|botin| botin.activa || p.botin_id == Some(botin.id))
        .map(|botin| (botin.id, botin.nombre)),
    ));
    Ok(vec![
        campo("tipo", "Tipo de partido", p.tipo_partido.as_i64())
            .opcion(opciones(
                TipoPartido::ALL.iter().map(|t| (t.as_i64(), t.label())),
            ))
            .seccion("Datos"),
        campo(
            "fecha",
            "Fecha y hora",
            dates::display_datetime(p.fecha_hora),
        )
        .ayuda("DD/MM/AAAA HH:MM"),
        campo("cancha", "Cancha", cancha).opcion(lista_canchas),
        campo("camiseta", "Camiseta", camiseta).opcion(lista_camisetas),
        campo("botin", "Botín", opcional(p.botin_id)).opcion(botines),
        campo("formato", "Formato", p.formato_partido.as_str()).opcion(opciones(
            FormatoPartido::ALL.iter().map(|f| (f.as_str(), f.label())),
        )),
        importe("precio", "Precio", p.precio).ayuda("Crea o actualiza el gasto de alquiler"),
        campo("goles", "Goles", p.goles).seccion("Resultado"),
        campo("asistencias", "Asistencias", p.asistencias),
        campo("minutos", "Minutos jugados", p.minutos_jugados),
        campo("rival", "Rival", &p.rival_nombre).solo_si("tipo", COMPETITIVO),
        campo("tipo_rival", "Tipo de rival", &p.tipo_rival).solo_si("tipo", COMPETITIVO),
        campo(
            "goles_equipo",
            "Goles de tu equipo",
            marcador(p.goles_equipo),
        )
        .ayuda("Vacío si no lo recuerdas")
        .solo_si("tipo", COMPETITIVO),
        campo("goles_rival", "Goles del rival", marcador(p.goles_rival))
            .solo_si("tipo", COMPETITIVO),
        campo("resultado", "Resultado", p.resultado.as_i64())
            .opcion(opciones(
                Resultado::ALL.iter().map(|r| (r.as_i64(), r.label())),
            ))
            .ayuda("«No aplica» lo calcula con el marcador")
            .solo_si("tipo", COMPETITIVO),
        campo("rendimiento", "Rendimiento", p.rendimiento_general)
            .escala()
            .seccion("Rendimiento"),
        campo("cansancio", "Cansancio", p.cansancio).escala(),
        campo("animo", "Estado de ánimo", p.estado_animo).escala(),
        campo("intensidad", "Intensidad", p.intensidad).escala(),
        campo("tecnico", "Rating técnico", p.rating_tecnico).escala(),
        campo("fisico", "Rating físico", p.rating_fisico).escala(),
        campo("mental", "Rating mental", p.rating_mental).escala(),
        campo("dolor", "Dolor físico", p.dolor_fisico.as_i64()).opcion(opciones(
            DolorFisico::ALL.iter().map(|d| (d.as_i64(), d.label())),
        )),
        campo("clima", "Clima", p.clima.as_i64())
            .opcion(opciones(Clima::ALL.iter().map(|c| (c.as_i64(), c.label()))))
            .seccion("Contexto"),
        campo("temperatura", "Temperatura (°C)", opcional(p.temperatura_c))
            .ayuda("Vacío: se completa con Open-Meteo"),
        campo(
            "estado_cancha",
            "Estado de cancha",
            p.estado_cancha.as_i64(),
        )
        .opcion(opciones(
            EstadoCancha::ALL.iter().map(|e| (e.as_i64(), e.label())),
        )),
        campo("posicion", "Posición jugada", &p.posicion_jugada),
        campo("arbitraje", "Arbitraje", p.arbitraje_score)
            .opcion(opciones(
                mifutbol_core::domain::Arbitraje::ALL
                    .iter()
                    .map(|a| (a.as_i64(), a.label())),
            ))
            .solo_si("tipo", COMPETITIVO),
        campo("tarjeta", "Tarjeta", p.tarjeta.as_i64()).opcion(opciones(
            Tarjeta::ALL.iter().map(|t| (t.as_i64(), t.label())),
        )),
        campo("en_contra", "Goles en contra", p.goles_en_contra),
        campo(
            "atajaste",
            "Atajaste todo el partido",
            p.atajaste_todo_el_partido.as_i64(),
        )
        .opcion(opciones(
            Atajaste::ALL.iter().map(|a| (a.as_i64(), a.label())),
        )),
        campo("tags", "Etiquetas", p.tags.join(", "))
            .ayuda("Separadas por comas")
            .seccion("Detalle"),
        campo("goles_detalle", "Detalle de goles", &p.goles_detalle).largo(),
        campo(
            "asistencias_detalle",
            "Detalle de asistencias",
            &p.asistencias_detalle,
        )
        .largo(),
        campo("eventos", "Eventos clave", &p.eventos_clave).largo(),
        campo("mejor", "Lo mejor", &p.lo_mejor).largo(),
        campo("mejorar", "Qué mejorar", &p.que_mejorar).largo(),
        campo("comentario", "Comentario", &p.comentario_personal).largo(),
    ])
}

/// Aplica el formulario sobre `p`; lo que el formulario no muestra se conserva.
fn leer(mut p: Partido, v: &Valores) -> Res<Partido> {
    p.tipo_partido = v.codigo("tipo", TipoPartido::from_i64)?;
    p.fecha_hora = v.fecha_hora("fecha")?;
    p.cancha_id = v.int("cancha")?;
    p.camiseta_id = v.int("camiseta")?;
    p.botin_id = v.int_opc("botin")?;
    p.formato_partido = FormatoPartido::from_str(v.txt("formato")).txt()?;
    p.precio = v.plata("precio")?;
    p.goles = v.int("goles")?;
    p.asistencias = v.int("asistencias")?;
    p.minutos_jugados = v.int("minutos")?;
    p.rival_nombre = v.s("rival");
    p.tipo_rival = v.s("tipo_rival");
    p.goles_equipo = v.int_opc("goles_equipo")?.unwrap_or(-1);
    p.goles_rival = v.int_opc("goles_rival")?.unwrap_or(-1);
    p.resultado = v.codigo("resultado", Resultado::from_i64)?;
    p.rendimiento_general = v.int("rendimiento")?;
    p.cansancio = v.int("cansancio")?;
    p.estado_animo = v.int("animo")?;
    p.intensidad = v.int("intensidad")?;
    p.rating_tecnico = v.int("tecnico")?;
    p.rating_fisico = v.int("fisico")?;
    p.rating_mental = v.int("mental")?;
    p.dolor_fisico = v.codigo("dolor", DolorFisico::from_i64)?;
    p.clima = v.codigo("clima", Clima::from_i64)?;
    p.temperatura_c = v.dec_opc("temperatura")?;
    p.estado_cancha = v.codigo("estado_cancha", EstadoCancha::from_i64)?;
    p.posicion_jugada = v.s("posicion");
    p.arbitraje_score = v.int("arbitraje")?;
    p.tarjeta = v.codigo("tarjeta", Tarjeta::from_i64)?;
    p.goles_en_contra = v.int("en_contra")?;
    p.atajaste_todo_el_partido = v.codigo("atajaste", Atajaste::from_i64)?;
    p.tags = v
        .txt("tags")
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect();
    p.goles_detalle = v.s("goles_detalle");
    p.asistencias_detalle = v.s("asistencias_detalle");
    p.eventos_clave = v.s("eventos");
    p.lo_mejor = v.s("mejor");
    p.que_mejorar = v.s("mejorar");
    p.comentario_personal = v.s("comentario");
    Ok(p)
}
