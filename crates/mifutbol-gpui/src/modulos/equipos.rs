//! Equipos, plantel y simulación de partidos.

use mifutbol_core::domain::{
    Equipo, EquipoFilter, Jugador, Posicion, TipoEquipo, TipoFutbol, dates,
};
use mifutbol_core::services::{equipo_service, simulacion_service};

use super::equipamiento::{ACTIVAR, activa, baja, estado_de, filtro_estado};
use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Modulo, Opciones, Res, Valores, accion, bloque_imagen, campo, casilla, col, dato, efecto,
    exige, fila, guardar_imagen, hecho, informe, no_disponible, opciones, selector, texto, titulo,
};

pub struct Equipos;

const SIMULAR: Accion = accion("simular", "Simular partido").form();

fn lista(cx: &Ctx) -> Res<Opciones> {
    Ok(opciones(
        equipo_service::listar(cx.db.conn(), &EquipoFilter::default())
            .txt()?
            .into_iter()
            .map(|equipo| (equipo.id, equipo.nombre)),
    ))
}

impl Modulo for Equipos {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Equipos", "Jugadores"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 1 {
            return jugadores(cx, q);
        }
        let filas = equipo_service::listar(
            cx.db.conn(),
            &EquipoFilter {
                texto: q.texto.clone(),
                estado: estado_de(q),
                ..EquipoFilter::default()
            },
        )
        .txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 220.),
                col("Tipo", 110.).tr(),
                col("Formato", 90.),
                col("Jugadores", 100.),
                col("Estado", 100.).tr(),
            ],
            filas: filas
                .into_iter()
                .map(|e| {
                    fila![e.id; e.nombre, e.tipo.label(), e.tipo_futbol.label(),
                        format!("{} / {}", e.jugadores_count, e.num_jugadores), activa(e.activa)]
                })
                .collect(),
            filtros: vec![filtro_estado(q)],
            acciones: vec![CREAR, SIMULAR, EDITAR, ACTIVAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        if q.pestana == 1 {
            return Ok(Vec::new());
        }
        let e = equipo_service::obtener(cx.db.conn(), id).txt()?;
        let mut bloques = vec![titulo(&e.nombre)];
        bloques.extend(bloque_imagen(cx, &e.imagen_ruta));
        bloques.push(dato("Tipo", e.tipo.label()));
        bloques.push(dato("Formato", e.tipo_futbol.label()));
        bloques.push(titulo("Plantel"));
        for j in &e.jugadores {
            let capitan = if j.es_capitan { " (C)" } else { "" };
            bloques.push(texto(format!(
                "#{} {}{capitan} · {}",
                j.numero,
                j.nombre,
                j.posicion.label()
            )));
        }
        Ok(bloques)
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        if accion == "simular" {
            let equipos = lista(cx)?;
            if equipos.len() < 2 {
                return Err("Para simular necesitas al menos dos equipos con jugadores".into());
            }
            return Ok(vec![
                campo("local", "Local", &equipos[0].0).opcion(equipos.clone()),
                campo("visitante", "Visitante", &equipos[1].0).opcion(equipos),
            ]);
        }
        if q.pestana == 1 {
            let j = match id {
                Some(id) => jugador(cx, q, id)?,
                None => jugador_vacio(equipo_elegido(cx, q)?),
            };
            return Ok(vec![
                campo("nombre", "Nombre", &j.nombre),
                campo("numero", "Dorsal", j.numero),
                campo("posicion", "Posición", j.posicion.as_i64()).opcion(opciones(
                    Posicion::ALL.iter().map(|p| (p.as_i64(), p.label())),
                )),
                campo("nacimiento", "Fecha de nacimiento", &j.fecha_nacimiento)
                    .ayuda("DD/MM/AAAA, para avisar su cumpleaños"),
                casilla("capitan", "Es capitán", j.es_capitan),
            ]);
        }
        let e = match id {
            Some(id) => equipo_service::obtener(cx.db.conn(), id).txt()?,
            None => equipo_vacio(),
        };
        Ok(vec![
            campo("nombre", "Nombre", &e.nombre),
            campo("tipo", "Tipo", e.tipo.as_i64()).opcion(opciones(
                TipoEquipo::ALL.iter().map(|t| (t.as_i64(), t.label())),
            )),
            campo("formato", "Formato", e.tipo_futbol.as_i64()).opcion(opciones(
                TipoFutbol::ALL.iter().map(|t| (t.as_i64(), t.label())),
            )),
            campo("imagen", "Imagen", &e.imagen_ruta).archivo(),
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
        match (q.pestana, accion) {
            (_, "simular") => {
                let conn = cx.db.conn();
                let local = equipo_service::obtener(conn, v.int("local")?).txt()?;
                let visitante = equipo_service::obtener(conn, v.int("visitante")?).txt()?;
                let simulacion = simulacion_service::simular_al_azar(&local, &visitante)?;
                Ok(efecto(format!(
                    "{} {} - {} {}",
                    local.nombre,
                    simulacion.goles_local,
                    simulacion.goles_visitante,
                    visitante.nombre
                ))
                .bloques(informe(simulacion.reporte)))
            }
            (1, "crear" | "editar") => {
                let mut j = match id {
                    Some(id) => jugador(cx, q, id)?,
                    None => jugador_vacio(equipo_elegido(cx, q)?),
                };
                j.nombre = v.s("nombre");
                j.numero = v.int("numero")?;
                j.posicion = v.codigo("posicion", Posicion::from_i64)?;
                j.es_capitan = v.si("capitan");
                j.fecha_nacimiento = match v.txt("nacimiento") {
                    "" => String::new(),
                    _ => dates::to_iso_date(v.fecha("nacimiento")?),
                };
                if id.is_some() {
                    equipo_service::actualizar_jugador(cx.db.conn_mut(), &j).txt()?;
                } else {
                    equipo_service::agregar_jugador(cx.db.conn_mut(), &mut j).txt()?;
                }
                hecho("Jugador guardado")
            }
            (1, "eliminar") => {
                equipo_service::eliminar_jugador(cx.db.conn(), exige(id)?).txt()?;
                hecho("Jugador eliminado")
            }
            (0, "crear" | "editar") => {
                let mut e = match id {
                    Some(id) => equipo_service::obtener(cx.db.conn(), id).txt()?,
                    None => equipo_vacio(),
                };
                e.nombre = v.s("nombre");
                e.tipo = v.codigo("tipo", TipoEquipo::from_i64)?;
                e.tipo_futbol = v.codigo("formato", TipoFutbol::from_i64)?;
                e.num_jugadores = equipo_service::jugadores_esperados(e.tipo_futbol);
                equipo_service::validar_equipo(&e).txt()?;
                e.imagen_ruta = guardar_imagen(cx, "equipo", v.txt("imagen"))?;
                if id.is_some() {
                    equipo_service::actualizar(cx.db.conn(), &e).txt()?;
                } else {
                    equipo_service::crear(cx.db.conn_mut(), &mut e).txt()?;
                }
                hecho("Equipo guardado")
            }
            (0, "activar") => {
                let e = equipo_service::obtener(cx.db.conn(), exige(id)?).txt()?;
                equipo_service::set_activa(cx.db.conn(), e.id, !e.activa).txt()?;
                hecho("Estado actualizado")
            }
            (0, "eliminar") => {
                let resultado = equipo_service::eliminar(cx.db.conn(), exige(id)?).txt()?;
                baja(matches!(
                    resultado,
                    equipo_service::ResultadoEliminacion::Eliminada
                ))
            }
            _ => no_disponible(),
        }
    }
}

fn equipo_elegido(cx: &Ctx, q: &Consulta) -> Res<i64> {
    selector(q, "equipo", "Equipo", lista(cx)?)
        .valor
        .parse()
        .map_err(|_| "Crea un equipo antes de cargar jugadores".to_string())
}

fn jugadores(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let filtro = selector(q, "equipo", "Equipo", lista(cx)?);
    let filas = match filtro.valor.parse() {
        Ok(id) => equipo_service::obtener(cx.db.conn(), id).txt()?.jugadores,
        Err(_) => Vec::new(),
    };
    Ok(Contenido {
        columnas: vec![
            col("Dorsal", 80.).num(),
            col("Nombre", 220.),
            col("Posición", 140.).tr(),
            col("Capitán", 90.),
            col("Nacimiento", 120.),
        ],
        filas: filas
            .into_iter()
            .map(|j| {
                fila![j.id; j.numero, j.nombre, j.posicion.label(), j.es_capitan,
                    dates::parse_date(&j.fecha_nacimiento).map_or_else(String::new, dates::display_date)]
            })
            .collect(),
        filtros: vec![filtro],
        acciones: vec![CREAR, EDITAR, ELIMINAR],
        ..Contenido::default()
    })
}

fn jugador(cx: &Ctx, q: &Consulta, id: i64) -> Res<Jugador> {
    equipo_service::obtener(cx.db.conn(), equipo_elegido(cx, q)?)
        .txt()?
        .jugadores
        .into_iter()
        .find(|jugador| jugador.id == id)
        .ok_or_else(|| "El jugador ya no existe".to_string())
}

const fn jugador_vacio(equipo_id: i64) -> Jugador {
    Jugador {
        id: 0,
        equipo_id,
        nombre: String::new(),
        numero: 10,
        posicion: Posicion::Mediocampista,
        es_capitan: false,
        fecha_nacimiento: String::new(),
    }
}

const fn equipo_vacio() -> Equipo {
    Equipo {
        id: 0,
        nombre: String::new(),
        tipo: TipoEquipo::Fijo,
        tipo_futbol: TipoFutbol::F5,
        num_jugadores: 5,
        partido_id: None,
        activa: true,
        imagen_ruta: String::new(),
        jugadores: Vec::new(),
    }
}
