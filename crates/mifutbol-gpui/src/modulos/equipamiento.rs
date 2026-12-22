//! Camisetas, canchas y botines.

use mifutbol_core::domain::{
    Botin, BotinFilter, Camiseta, CamisetaFilter, Cancha, CanchaFilter, Cents, EstadoFiltro,
    EstadoFisico, ServiciosCancha, Superficie, TechadaEstado, TipoCancha, dates,
};
use mifutbol_core::services::{botin_service, camiseta_service, cancha_service};

use super::{
    Accion, Bloque, CREAR, Campo, Celda, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto,
    EnTexto, Filtro, Modulo, Res, Tipo, Valores, accion, bloque_imagen, campo, casilla, col, dato,
    efecto, exige, fila, filtro, guardar_imagen, hecho, importe, informe, no_disponible, opcional,
    opciones, titulo,
};

pub(super) const ACTIVAR: Accion = accion("activar", "Activar / desactivar").fila();
const SORTEAR: Accion = accion("sortear", "Sortear");
const REINICIAR: Accion = accion("reiniciar", "Reiniciar sorteo")
    .confirmar("¿Reiniciar el sorteo? Todas vuelven a participar.");
const PREDETERMINAR: Accion = accion("predeterminar", "Fijar predeterminado").fila();

pub(super) fn filtro_estado(q: &Consulta) -> Filtro {
    filtro(
        q,
        "estado",
        "Estado",
        opciones([(1, "Activas"), (2, "Inactivas")]),
    )
}

pub(super) fn estado_de(q: &Consulta) -> EstadoFiltro {
    match q.filtro("estado") {
        "1" => EstadoFiltro::Activas,
        "2" => EstadoFiltro::Inactivas,
        _ => EstadoFiltro::Todas,
    }
}

pub(super) fn activa(valor: bool) -> Celda {
    Celda::from(if valor { "Activa" } else { "Inactiva" })
}

/// Mensaje de una baja: con historial solo se desactiva (regla R10).
pub(super) fn baja(eliminada: bool) -> Res<Efecto> {
    hecho(if eliminada {
        "Registro eliminado"
    } else {
        "Tiene historial: se desactivó en lugar de eliminarse"
    })
}

pub struct Camisetas;

impl Modulo for Camisetas {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Catálogo", "Uso"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 1 {
            return Ok(Contenido {
                bloques: informe(camiseta_service::grafico_uso(cx.db.conn()).txt()?),
                ..Contenido::default()
            });
        }
        let filas = camiseta_service::listar(
            cx.db.conn(),
            &CamisetaFilter {
                texto: q.texto.clone(),
                estado: estado_de(q),
                ..CamisetaFilter::default()
            },
        )
        .txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 200.),
                col("Estado", 90.).tr(),
                col("Partidos", 90.).num(),
                col("Goles", 80.).num(),
                col("Asistencias", 100.).num(),
                col("V", 50.).num(),
                col("E", 50.).num(),
                col("D", 50.).num(),
            ],
            filas: filas
                .into_iter()
                .map(|c| {
                    fila![c.id; c.nombre, activa(c.activa), c.partidos, c.goles, c.asistencias,
                        c.victorias, c.empates, c.derrotas]
                })
                .collect(),
            filtros: vec![filtro_estado(q)],
            acciones: vec![CREAR, SORTEAR, REINICIAR, EDITAR, ACTIVAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let c = camiseta_service::obtener(cx.db.conn(), id).txt()?;
        let uso = camiseta_service::ficha(cx.db.conn(), id).txt()?;
        let mut bloques = vec![titulo(&c.nombre)];
        bloques.extend(bloque_imagen(cx, &c.imagen_ruta));
        bloques.extend([
            dato("Marca", &c.marca),
            dato("Modelo", &c.modelo),
            dato("Temporada", &c.temporada),
            dato(
                "Colores",
                mifutbol_core::util::text::join_non_empty(
                    &c.color_principal,
                    &c.color_secundario,
                    " / ",
                ),
            ),
            dato("Estado físico", c.estado_fisico.label()),
            dato(
                "Compra",
                c.fecha_compra.map_or_else(String::new, dates::display_date),
            ),
            dato("Costo", c.costo.display_ars()),
            dato("Proveedor", &c.proveedor),
        ]);
        if c.fue_regalo {
            bloques.push(dato("Regalo de", &c.regalo_de));
        }
        bloques.extend([
            dato("Sorteada", if c.sorteada { "Sí" } else { "No" }),
            dato("Observaciones", &c.observaciones),
            titulo("Historial"),
            dato("Partidos", uso.partidos),
            dato("Goles", uso.goles),
            dato("Asistencias", uso.asistencias),
            dato("Lesiones", uso.lesiones),
        ]);
        Ok(bloques)
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let c = match id {
            Some(id) => camiseta_service::obtener(cx.db.conn(), id).txt()?,
            None => camiseta_vacia(),
        };
        Ok(vec![
            campo("nombre", "Nombre", &c.nombre),
            campo("marca", "Marca", &c.marca),
            campo("modelo", "Modelo", &c.modelo),
            campo("temporada", "Temporada", &c.temporada),
            campo("principal", "Color principal", &c.color_principal),
            campo("secundario", "Color secundario", &c.color_secundario),
            campo("estado", "Estado físico", c.estado_fisico.as_str()).opcion(opciones(
                EstadoFisico::ALL.iter().map(|e| (e.as_str(), e.label())),
            )),
            campo(
                "compra",
                "Fecha de compra",
                c.fecha_compra.map_or_else(String::new, dates::display_date),
            )
            .ayuda("DD/MM/AAAA"),
            importe("costo", "Costo", c.costo),
            campo("proveedor", "Proveedor", &c.proveedor),
            campo("imagen", "Imagen", &c.imagen_ruta).archivo(),
            casilla("regalo", "Fue un regalo", c.fue_regalo),
            campo("regalo_de", "Regalo de", &c.regalo_de).solo_si("regalo", &["1"]),
            campo("observaciones", "Observaciones", &c.observaciones).largo(),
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
                let mut c = match id {
                    Some(id) => camiseta_service::obtener(conn, id).txt()?,
                    None => camiseta_vacia(),
                };
                c.nombre = v.s("nombre");
                c.marca = v.s("marca");
                c.modelo = v.s("modelo");
                c.temporada = v.s("temporada");
                c.color_principal = v.s("principal");
                c.color_secundario = v.s("secundario");
                c.estado_fisico = EstadoFisico::from_str(v.txt("estado")).txt()?;
                c.fecha_compra = if v.txt("compra").is_empty() {
                    None
                } else {
                    Some(v.fecha("compra")?)
                };
                c.costo = v.plata("costo")?;
                c.proveedor = v.s("proveedor");
                c.fue_regalo = v.si("regalo");
                c.regalo_de = v.s("regalo_de");
                c.observaciones = v.s("observaciones");
                camiseta_service::validar(&c).txt()?;
                c.imagen_ruta = guardar_imagen(cx, "camiseta", v.txt("imagen"))?;
                if id.is_some() {
                    camiseta_service::actualizar(conn, &c).txt()?;
                } else {
                    camiseta_service::crear(conn, &mut c).txt()?;
                }
                hecho("Camiseta guardada")
            }
            "activar" => {
                let c = camiseta_service::obtener(conn, exige(id)?).txt()?;
                camiseta_service::set_activa(conn, c.id, !c.activa).txt()?;
                hecho("Estado actualizado")
            }
            "eliminar" => {
                let resultado = camiseta_service::eliminar(conn, exige(id)?).txt()?;
                baja(matches!(
                    resultado,
                    camiseta_service::ResultadoEliminacion::Eliminada
                ))
            }
            "sortear" => match camiseta_service::sortear(conn).txt()? {
                Some(c) => {
                    let mut bloques = vec![titulo("Camiseta sorteada"), titulo(&c.nombre)];
                    bloques.extend(bloque_imagen(cx, &c.imagen_ruta));
                    Ok(efecto("Sorteo realizado").bloques(bloques))
                }
                None => Err("No hay camisetas activas para sortear".to_string()),
            },
            "reiniciar" => {
                camiseta_service::reiniciar_sorteo(conn).txt()?;
                hecho("Sorteo reiniciado")
            }
            _ => no_disponible(),
        }
    }
}

const fn camiseta_vacia() -> Camiseta {
    Camiseta {
        id: 0,
        nombre: String::new(),
        color_principal: String::new(),
        color_secundario: String::new(),
        marca: String::new(),
        modelo: String::new(),
        temporada: String::new(),
        estado_fisico: EstadoFisico::Nueva,
        fecha_compra: None,
        costo: Cents::ZERO,
        observaciones: String::new(),
        proveedor: String::new(),
        fue_regalo: false,
        regalo_de: String::new(),
        imagen_ruta: String::new(),
        activa: true,
        sorteada: false,
    }
}

pub struct Botines;

impl Modulo for Botines {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let filas = botin_service::listar(
            cx.db.conn(),
            &BotinFilter {
                texto: q.texto.clone(),
                estado: estado_de(q),
                ..BotinFilter::default()
            },
        )
        .txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 260.),
                col("Estado", 100.).tr(),
                col("Partidos", 90.).num(),
                col("Predeterminado", 130.),
                col("Sorteado", 100.),
            ],
            filas: filas
                .into_iter()
                .map(|b| {
                    fila![b.id; b.nombre, activa(b.activa), b.partidos, b.predeterminado, b.sorteada]
                })
                .collect(),
            filtros: vec![filtro_estado(q)],
            acciones: vec![
                CREAR,
                SORTEAR,
                REINICIAR,
                PREDETERMINAR,
                EDITAR,
                ACTIVAR,
                ELIMINAR,
            ],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let b = botin_service::obtener(cx.db.conn(), id).txt()?;
        let mut bloques = vec![titulo(&b.nombre)];
        bloques.extend(bloque_imagen(cx, &b.imagen_ruta));
        bloques.push(dato("Estado", if b.activa { "Activa" } else { "Inactiva" }));
        bloques.push(dato("Sorteado", if b.sorteada { "Sí" } else { "No" }));
        Ok(bloques)
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let (nombre, imagen) = match id {
            Some(id) => {
                let b = botin_service::obtener(cx.db.conn(), id).txt()?;
                (b.nombre, b.imagen_ruta)
            }
            None => Default::default(),
        };
        Ok(vec![
            campo("nombre", "Nombre", nombre),
            campo("imagen", "Imagen", imagen).archivo(),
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
                let mut b = match id {
                    Some(id) => botin_service::obtener(conn, id).txt()?,
                    None => Botin {
                        id: 0,
                        nombre: String::new(),
                        imagen_ruta: String::new(),
                        activa: true,
                        sorteada: false,
                    },
                };
                b.nombre = v.s("nombre");
                botin_service::validar(&b).txt()?;
                b.imagen_ruta = guardar_imagen(cx, "botin", v.txt("imagen"))?;
                if id.is_some() {
                    botin_service::actualizar(conn, &b).txt()?;
                } else {
                    botin_service::crear(conn, &mut b).txt()?;
                }
                hecho("Botín guardado")
            }
            "activar" => {
                let b = botin_service::obtener(conn, exige(id)?).txt()?;
                botin_service::set_activa(conn, b.id, !b.activa).txt()?;
                hecho("Estado actualizado")
            }
            "predeterminar" => {
                botin_service::fijar_predeterminado(conn, exige(id)?).txt()?;
                hecho("Botín predeterminado actualizado")
            }
            "eliminar" => {
                let resultado = botin_service::eliminar(conn, exige(id)?).txt()?;
                baja(matches!(
                    resultado,
                    botin_service::ResultadoEliminacion::Eliminada
                ))
            }
            "sortear" => match botin_service::sortear(conn).txt()? {
                Some(b) => {
                    let mut bloques = vec![titulo("Botín sorteado"), titulo(&b.nombre)];
                    bloques.extend(bloque_imagen(cx, &b.imagen_ruta));
                    Ok(efecto("Sorteo realizado").bloques(bloques))
                }
                None => Err("No hay botines activos para sortear".to_string()),
            },
            "reiniciar" => {
                botin_service::reiniciar_sorteo(conn).txt()?;
                hecho("Sorteo reiniciado")
            }
            _ => no_disponible(),
        }
    }
}

pub struct Canchas;

/// Minutos desde medianoche como `HH:MM`.
fn hora(minutos: Option<i64>) -> String {
    minutos.map_or_else(String::new, |m| format!("{:02}:{:02}", m / 60, m % 60))
}

fn leer_hora(v: &Valores, clave: &str) -> Res<Option<i64>> {
    match v.txt(clave) {
        "" => Ok(None),
        valor => dates::parse_time(valor)
            .map(|h| Some(i64::from(h.hour()) * 60 + i64::from(h.minute())))
            .ok_or_else(|| format!("Hora inválida: «{valor}» (usa HH:MM)")),
    }
}

fn unir<T: Copy>(lista: &[T], nombre: fn(T) -> &'static str) -> String {
    lista
        .iter()
        .map(|valor| nombre(*valor))
        .collect::<Vec<_>>()
        .join(", ")
}

fn codigos<T: Copy>(lista: &[T], codigo: fn(T) -> i64) -> String {
    lista
        .iter()
        .map(|valor| codigo(*valor).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

impl Modulo for Canchas {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let filas = cancha_service::listar(
            cx.db.conn(),
            &CanchaFilter {
                texto: q.texto.clone(),
                estado: estado_de(q),
                ..CanchaFilter::default()
            },
        )
        .txt()?;
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 200.),
                col("Localidad", 140.),
                col("Estado", 90.).tr(),
                col("Partidos", 90.).num(),
                col("Rendimiento", 110.).num(),
                col("Goles", 70.).num(),
                col("Asistencias", 100.).num(),
                col("V", 50.).num(),
                col("E", 50.).num(),
                col("D", 50.).num(),
            ],
            filas: filas
                .into_iter()
                .map(|c| {
                    fila![c.id; c.nombre, c.localidad, activa(c.activa), c.partidos,
                        c.rendimiento_promedio, c.goles, c.asistencias, c.victorias, c.empates,
                        c.derrotas]
                })
                .collect(),
            filtros: vec![filtro_estado(q)],
            acciones: vec![CREAR, EDITAR, ACTIVAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let c = cancha_service::obtener(cx.db.conn(), id).txt()?;
        let mut bloques = vec![titulo(&c.nombre)];
        bloques.extend(bloque_imagen(cx, &c.imagen_ruta));
        let servicios: Vec<&str> = [
            (c.tiene_iluminacion, "iluminación"),
            (c.servicios.vestuarios, "vestuarios"),
            (c.servicios.duchas, "duchas"),
            (c.servicios.buffet, "buffet"),
            (c.servicios.estacionamiento, "estacionamiento"),
            (c.tiene_grabacion, "grabación"),
            (c.tiene_marcador == TechadaEstado::Techada, "marcador"),
        ]
        .into_iter()
        .filter_map(|(tiene, nombre)| tiene.then_some(nombre))
        .collect();
        bloques.extend([
            dato("Dirección", &c.direccion),
            dato("Localidad", &c.localidad),
            dato("Teléfono", &c.telefono),
            dato("Contacto alternativo", &c.contacto_alt),
            dato("Tipos", unir(&c.tipos, TipoCancha::label)),
            dato("Superficies", unir(&c.superficies, Superficie::label)),
            dato("Techada", c.techada.label()),
            dato(
                "Horario",
                mifutbol_core::util::text::join_non_empty(
                    &hora(c.horario_apertura_min),
                    &hora(c.horario_cierre_min),
                    " - ",
                ),
            ),
            dato("Precio de día", c.precio_dia.display_ars()),
            dato("Precio de noche", c.precio_noche.display_ars()),
            dato("Canchas en el predio", c.cantidad_canchas),
            dato("Servicios", servicios.join(", ")),
            dato("Condición", &c.estado),
            dato("Descripción", &c.descripcion),
        ]);
        if let (Some(latitud), Some(longitud)) = (c.latitud, c.longitud) {
            bloques.push(dato("Coordenadas", format!("{latitud:.5}, {longitud:.5}")));
        }
        Ok(bloques)
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let c = match id {
            Some(id) => cancha_service::obtener(cx.db.conn(), id).txt()?,
            None => cancha_vacia(),
        };
        let techo = || opciones(TechadaEstado::ALL.iter().map(|t| (t.as_i64(), t.label())));
        Ok(vec![
            campo("nombre", "Nombre", &c.nombre).seccion("Datos"),
            campo("direccion", "Dirección", &c.direccion),
            campo("localidad", "Localidad", &c.localidad),
            campo("telefono", "Teléfono", &c.telefono),
            campo("contacto", "Contacto alternativo", &c.contacto_alt),
            campo("latitud", "Latitud", opcional(c.latitud))
                .ayuda("Con coordenadas se completa el clima"),
            campo("longitud", "Longitud", opcional(c.longitud)),
            campo("imagen", "Imagen", &c.imagen_ruta).archivo(),
            campo("tipos", "Tipos", codigos(&c.tipos, TipoCancha::as_i64))
                .tipo(Tipo::Multi(opciones(
                    TipoCancha::ALL.iter().map(|t| (t.as_i64(), t.label())),
                )))
                .seccion("Cancha"),
            campo(
                "superficies",
                "Superficies",
                codigos(&c.superficies, Superficie::as_i64),
            )
            .tipo(Tipo::Multi(opciones(
                Superficie::ALL.iter().map(|s| (s.as_i64(), s.label())),
            ))),
            campo("techada", "Techada", c.techada.as_i64()).opcion(techo()),
            campo("marcador", "Tiene marcador", c.tiene_marcador.as_i64()).opcion(opciones([
                (1, "Sí"),
                (2, "No"),
                (0, "No se"),
            ])),
            campo("cantidad", "Canchas en el predio", c.cantidad_canchas),
            campo("estado", "Condición", &c.estado),
            campo("apertura", "Abre", hora(c.horario_apertura_min)).ayuda("HH:MM"),
            campo("cierre", "Cierra", hora(c.horario_cierre_min)).ayuda("HH:MM"),
            importe("precio_dia", "Precio de día", c.precio_dia),
            importe("precio_noche", "Precio de noche", c.precio_noche),
            casilla("iluminacion", "Iluminación", c.tiene_iluminacion).seccion("Servicios"),
            casilla("vestuarios", "Vestuarios", c.servicios.vestuarios),
            casilla("duchas", "Duchas", c.servicios.duchas),
            casilla("buffet", "Buffet", c.servicios.buffet),
            casilla(
                "estacionamiento",
                "Estacionamiento",
                c.servicios.estacionamiento,
            ),
            casilla("grabacion", "Grabación", c.tiene_grabacion),
            campo("descripcion", "Descripción", &c.descripcion).largo(),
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
        match accion {
            "crear" | "editar" => {
                let base = match id {
                    Some(id) => cancha_service::obtener(cx.db.conn(), id).txt()?,
                    None => cancha_vacia(),
                };
                let mut c = leer_cancha(base, v)?;
                cancha_service::validar(&c).txt()?;
                c.imagen_ruta = guardar_imagen(cx, "cancha", v.txt("imagen"))?;
                if id.is_some() {
                    cancha_service::actualizar(cx.db.conn_mut(), &c).txt()?;
                } else {
                    cancha_service::crear(cx.db.conn_mut(), &mut c).txt()?;
                }
                hecho("Cancha guardada")
            }
            "activar" => {
                let c = cancha_service::obtener(cx.db.conn(), exige(id)?).txt()?;
                cancha_service::set_activa(cx.db.conn(), c.id, !c.activa).txt()?;
                hecho("Estado actualizado")
            }
            "eliminar" => {
                let resultado = cancha_service::eliminar(cx.db.conn(), exige(id)?).txt()?;
                baja(matches!(
                    resultado,
                    cancha_service::ResultadoEliminacion::Eliminada
                ))
            }
            _ => no_disponible(),
        }
    }
}

fn leer_cancha(mut c: Cancha, v: &Valores) -> Res<Cancha> {
    c.nombre = v.s("nombre");
    c.direccion = v.s("direccion");
    c.localidad = v.s("localidad");
    c.telefono = v.s("telefono");
    c.contacto_alt = v.s("contacto");
    c.latitud = v.dec_opc("latitud")?;
    c.longitud = v.dec_opc("longitud")?;
    c.tipos = v
        .lista("tipos")
        .map(TipoCancha::from_i64)
        .collect::<Result<_, _>>()
        .txt()?;
    c.superficies = v
        .lista("superficies")
        .map(Superficie::from_i64)
        .collect::<Result<_, _>>()
        .txt()?;
    c.techada = v.codigo("techada", TechadaEstado::from_i64)?;
    c.tiene_marcador = v.codigo("marcador", TechadaEstado::from_i64)?;
    c.cantidad_canchas = v.int("cantidad")?;
    c.estado = v.s("estado");
    c.horario_apertura_min = leer_hora(v, "apertura")?;
    c.horario_cierre_min = leer_hora(v, "cierre")?;
    c.precio_dia = v.plata("precio_dia")?;
    c.precio_noche = v.plata("precio_noche")?;
    c.tiene_iluminacion = v.si("iluminacion");
    c.servicios = ServiciosCancha {
        vestuarios: v.si("vestuarios"),
        duchas: v.si("duchas"),
        buffet: v.si("buffet"),
        estacionamiento: v.si("estacionamiento"),
    };
    c.tiene_grabacion = v.si("grabacion");
    c.descripcion = v.s("descripcion");
    Ok(c)
}

fn cancha_vacia() -> Cancha {
    Cancha {
        id: 0,
        nombre: String::new(),
        telefono: String::new(),
        direccion: String::new(),
        localidad: String::new(),
        tipos: vec![TipoCancha::F5],
        superficies: vec![Superficie::Sintetico],
        techada: TechadaEstado::NoSe,
        tiene_iluminacion: false,
        horario_apertura_min: None,
        horario_cierre_min: None,
        precio_dia: Cents::ZERO,
        precio_noche: Cents::ZERO,
        servicios: ServiciosCancha::default(),
        cantidad_canchas: 1,
        estado: String::new(),
        descripcion: String::new(),
        contacto_alt: String::new(),
        latitud: None,
        longitud: None,
        tiene_grabacion: false,
        tiene_marcador: TechadaEstado::NoSe,
        imagen_ruta: String::new(),
        activa: true,
    }
}
