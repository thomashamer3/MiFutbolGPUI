//! Colecciones, tiendas, multimedia, amigos y resumen compartible.

use std::path::Path;

use mifutbol_core::db::estadisticas_repo;
use mifutbol_core::domain::amigos::Amigo;
use mifutbol_core::domain::colecciones::{ESTADOS_ITEM, InventarioItem, TIPOS_ITEM, etiqueta};
use mifutbol_core::domain::equipamiento::{self, Equipamiento};
use mifutbol_core::domain::media::{MediaItem, TipoMedia};
use mifutbol_core::domain::resumen::ResumenFormato;
use mifutbol_core::domain::tiendas::Tienda;
use mifutbol_core::domain::{Cents, dates};
use mifutbol_core::services::{
    amigos_service, colecciones_service, equipamiento_service, informe_service, media_service,
    resumen_anual_service, resumen_service, tiendas_service,
};

use super::partidos::{camisetas, lista_partidos};
use super::{
    Accion, Bloque, CREAR, Campo, Celda, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto,
    EnTexto, Filtro, Modulo, Opciones, Res, Valores, abrir_url, accion, campo, casilla, col, dato,
    efecto, exige, fila, filtro, hecho, hecho_con, importe, informe, no_disponible, opcional,
    opciones, selector, solo_bloques, texto, titulo,
};

const ABRIR_ENLACE: Accion = accion("abrir", "Abrir enlace").fila();

/// Fecha opcional guardada como texto ISO por el núcleo.
fn fecha_iso(v: &Valores, clave: &'static str) -> Res<String> {
    match v.txt(clave) {
        "" => Ok(String::new()),
        _ => Ok(dates::to_iso_date(v.fecha(clave)?)),
    }
}

/// Texto ISO como `DD/MM/AAAA`; lo que no es fecha queda como está.
fn mostrar_fecha(texto: &str) -> String {
    dates::parse_date(texto).map_or_else(|| texto.to_string(), dates::display_date)
}

// --- Colecciones ------------------------------------------------------------

pub struct Colecciones;

const SINCRONIZAR: Accion = accion("sincronizar", "Traer camisetas");
const EXPORTAR_COPIA: Accion = accion("exportar_copia", "Exportar copia JSON");
const IMPORTAR_COPIA: Accion = accion("importar_copia", "Importar copia JSON")
    .archivo()
    .confirmar("¿Importar la copia? Puede modificar el inventario y las colecciones actuales.");
const AGREGAR: Accion = accion("agregar", "Agregar artículo").form();
const QUITAR: Accion = accion("quitar", "Quitar de la colección").fila();

fn elegir_coleccion(cx: &Ctx, q: &Consulta) -> Res<Filtro> {
    let lista = colecciones_service::listar_colecciones(cx.db.conn()).txt()?;
    Ok(selector(
        q,
        "coleccion",
        "Colección",
        opciones(lista.into_iter().map(|c| (c.id, c.nombre))),
    ))
}

fn coleccion_elegida(cx: &Ctx, q: &Consulta) -> Res<i64> {
    elegir_coleccion(cx, q)?
        .valor
        .parse()
        .map_err(|_| "Crea una colección primero".to_string())
}

fn listado_items(items: Vec<InventarioItem>) -> Contenido {
    Contenido {
        columnas: vec![
            col("Nombre", 240.),
            col("Tipo", 120.).tr(),
            col("Estado", 100.).tr(),
            col("Valor", 120.).num(),
            col("Compra", 120.),
            col("Colecciones", 110.).num(),
        ],
        filas: items
            .into_iter()
            .map(|i| {
                fila![i.id; i.nombre_visible, etiqueta(&TIPOS_ITEM, i.tipo),
                    etiqueta(&ESTADOS_ITEM, i.estado), i.valor, mostrar_fecha(&i.fecha_compra),
                    i.colecciones]
            })
            .collect(),
        ..Contenido::default()
    }
}

impl Modulo for Colecciones {
    fn pestanas(&self) -> &'static [&'static str] {
        &[
            "Inventario",
            "Colecciones",
            "Contenido",
            "Equipamiento",
            "Uso del equipamiento",
        ]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        match q.pestana {
            1 => Ok(Contenido {
                columnas: vec![
                    col("Nombre", 240.),
                    col("Artículos", 100.).num(),
                    col("Descripción", 420.),
                ],
                filas: colecciones_service::listar_colecciones(conn)
                    .txt()?
                    .into_iter()
                    .map(|c| fila![c.id; c.nombre, c.items, c.descripcion])
                    .collect(),
                acciones: vec![CREAR, EDITAR, ELIMINAR],
                ..Contenido::default()
            }),
            2 => {
                let elegida = elegir_coleccion(cx, q)?;
                let items = match elegida.valor.parse() {
                    Ok(id) => colecciones_service::items_de(conn, id).txt()?,
                    Err(_) => Vec::new(),
                };
                Ok(Contenido {
                    filtros: vec![elegida],
                    acciones: vec![AGREGAR, QUITAR],
                    ..listado_items(items)
                })
            }
            3 => equipamiento_listado(cx),
            4 => Ok(solo_bloques(informe(
                equipamiento_service::estadisticas(conn).txt()?,
            ))),
            _ => {
                let buscado = q.texto.to_lowercase();
                let (tipo, estado) = (q.id("tipo"), q.id("estado"));
                let items = colecciones_service::listar_items(conn)
                    .txt()?
                    .into_iter()
                    .filter(|i| tipo.is_none_or(|t| i.tipo == t))
                    .filter(|i| estado.is_none_or(|e| i.estado == e))
                    .filter(|i| i.nombre_visible.to_lowercase().contains(&buscado))
                    .collect();
                Ok(Contenido {
                    filtros: vec![
                        filtro(q, "tipo", "Tipo", opciones(TIPOS_ITEM)),
                        filtro(q, "estado", "Estado", opciones(ESTADOS_ITEM)),
                    ],
                    acciones: vec![
                        CREAR,
                        SINCRONIZAR,
                        EXPORTAR_COPIA,
                        IMPORTAR_COPIA,
                        EDITAR,
                        ELIMINAR,
                    ],
                    buscable: true,
                    ..listado_items(items)
                })
            }
        }
    }

    fn formulario(&self, cx: &mut Ctx, q: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let conn = cx.db.conn();
        match q.pestana {
            1 => {
                let actual = colecciones_service::listar_colecciones(conn)
                    .txt()?
                    .into_iter()
                    .find(|c| Some(c.id) == id);
                let (nombre, descripcion) =
                    actual.map_or_else(Default::default, |c| (c.nombre, c.descripcion));
                Ok(vec![
                    campo("nombre", "Nombre", nombre),
                    campo("descripcion", "Descripción", descripcion).largo(),
                ])
            }
            2 => {
                let coleccion = coleccion_elegida(cx, q)?;
                let dentro: Vec<i64> = colecciones_service::items_de(conn, coleccion)
                    .txt()?
                    .iter()
                    .map(|i| i.id)
                    .collect();
                let libres: Opciones = opciones(
                    colecciones_service::listar_items(conn)
                        .txt()?
                        .into_iter()
                        .filter(|i| !dentro.contains(&i.id))
                        .map(|i| (i.id, i.nombre_visible)),
                );
                let Some((primero, _)) = libres.first() else {
                    return Err("No quedan artículos del inventario por agregar".into());
                };
                Ok(vec![
                    campo("item", "Artículo", primero).opcion(libres.clone()),
                ])
            }
            3 => campos_equipamiento(cx, id),
            _ => campos_item(cx, id),
        }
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
            (0, "crear" | "editar") => {
                let item = InventarioItem {
                    id: id.unwrap_or(0),
                    tipo: v.int("tipo")?,
                    nombre: v.s("nombre"),
                    nombre_visible: String::new(),
                    estado: v.int("estado")?,
                    valor: v.dec_opc("valor")?.unwrap_or(0.0),
                    fecha_compra: fecha_iso(v, "compra")?,
                    camiseta_id: v.int_opc("camiseta")?,
                    colecciones: 0,
                };
                colecciones_service::guardar_item(cx.db.conn(), &item).txt()?;
                hecho("Artículo guardado")
            }
            (0, "eliminar") => {
                colecciones_service::eliminar_item(cx.db.conn(), exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            (0, "sincronizar") => {
                let nuevas = colecciones_service::sincronizar_camisetas(cx.db.conn()).txt()?;
                hecho_con("Inventario actualizado", "Camisetas agregadas", nuevas)
            }
            (0, "exportar_copia") => {
                let ruta = colecciones_service::exportar_backup(cx.db.conn(), &cx.paths.export_dir)
                    .txt()?;
                hecho_con("Exportación lista", "Archivo", ruta.display())
            }
            (0, "importar_copia") => {
                let ruta = Path::new(v.txt("archivo"));
                let r = colecciones_service::importar_backup(cx.db.conn_mut(), ruta).txt()?;
                Ok(efecto("Importación terminada").bloques(vec![
                    dato("Colecciones", r.colecciones),
                    dato("Artículos", r.items),
                    dato("Relaciones", r.relaciones),
                ]))
            }
            (1, "crear" | "editar") => {
                colecciones_service::guardar_coleccion(
                    cx.db.conn(),
                    id.unwrap_or(0),
                    v.txt("nombre"),
                    v.txt("descripcion"),
                )
                .txt()?;
                hecho("Colección guardada")
            }
            (1, "eliminar") => {
                colecciones_service::eliminar_coleccion(cx.db.conn(), exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            (2, "agregar") => {
                let coleccion = coleccion_elegida(cx, q)?;
                colecciones_service::agregar(cx.db.conn(), coleccion, v.int("item")?).txt()?;
                hecho("Colección guardada")
            }
            (2, "quitar") => {
                let coleccion = coleccion_elegida(cx, q)?;
                colecciones_service::quitar(cx.db.conn(), coleccion, exige(id)?).txt()?;
                hecho("Colección guardada")
            }
            (3, "crear" | "editar") => {
                let e = Equipamiento {
                    id: id.unwrap_or(0),
                    tipo: v.int("tipo")?,
                    marca: v.s("marca"),
                    modelo: v.s("modelo"),
                    fecha_compra: fecha_iso(v, "compra")?,
                    precio: v.plata("precio")?,
                    partidos_usados: v.int("partidos")?,
                    estado_fisico: v.int("estado")?,
                    rating: v.int("rating")?,
                    notas: v.s("notas"),
                    activo: v.si("activo"),
                };
                if id.is_some() {
                    equipamiento_service::actualizar(cx.db.conn(), &e).txt()?;
                } else {
                    equipamiento_service::crear(cx.db.conn(), &e).txt()?;
                }
                hecho("Equipamiento guardado")
            }
            (3, "eliminar") => {
                equipamiento_service::eliminar(cx.db.conn(), exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

fn campos_item(cx: &Ctx, id: Option<i64>) -> Res<Vec<Campo>> {
    let item = colecciones_service::listar_items(cx.db.conn())
        .txt()?
        .into_iter()
        .find(|i| Some(i.id) == id)
        .unwrap_or_else(|| InventarioItem {
            id: 0,
            tipo: 1,
            nombre: String::new(),
            nombre_visible: String::new(),
            estado: 0,
            valor: 0.0,
            fecha_compra: String::new(),
            camiseta_id: None,
            colecciones: 0,
        });
    let mut vinculo = vec![(String::new(), "Sin vincular".to_string())];
    vinculo.extend(camisetas(cx, item.camiseta_id)?);
    Ok(vec![
        campo("tipo", "Tipo", item.tipo).opcion(opciones(TIPOS_ITEM)),
        campo("camiseta", "Camiseta vinculada", opcional(item.camiseta_id))
            .opcion(vinculo)
            .ayuda("Usa el nombre de la camiseta")
            .solo_si("tipo", &["1"]),
        campo("nombre", "Nombre", &item.nombre),
        campo("estado", "Estado", item.estado).opcion(opciones(ESTADOS_ITEM)),
        campo("valor", "Valor", item.valor),
        campo(
            "compra",
            "Fecha de compra",
            mostrar_fecha(&item.fecha_compra),
        )
        .ayuda("DD/MM/AAAA"),
    ])
}

fn equipamiento_listado(cx: &Ctx) -> Res<Contenido> {
    Ok(Contenido {
        columnas: vec![
            col("Tipo", 110.).tr(),
            col("Marca", 140.),
            col("Modelo", 160.),
            col("Compra", 110.),
            col("Precio", 120.).num(),
            col("Partidos", 90.).num(),
            col("Estado físico", 120.).tr(),
            col("Rating", 80.).num(),
            col("Activo", 80.),
        ],
        filas: equipamiento_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .map(|e| {
                fila![e.id; equipamiento::etiqueta(equipamiento::TIPOS, e.tipo), e.marca, e.modelo,
                    mostrar_fecha(&e.fecha_compra), e.precio, e.partidos_usados,
                    equipamiento::etiqueta(equipamiento::ESTADOS, e.estado_fisico), e.rating,
                    e.activo]
            })
            .collect(),
        acciones: vec![CREAR, EDITAR, ELIMINAR],
        ..Contenido::default()
    })
}

fn campos_equipamiento(cx: &Ctx, id: Option<i64>) -> Res<Vec<Campo>> {
    let e = equipamiento_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .find(|e| Some(e.id) == id)
        .unwrap_or_else(|| Equipamiento {
            id: 0,
            tipo: 1,
            marca: String::new(),
            modelo: String::new(),
            fecha_compra: String::new(),
            precio: Cents::ZERO,
            partidos_usados: 0,
            estado_fisico: 1,
            rating: 5,
            notas: String::new(),
            activo: true,
        });
    Ok(vec![
        campo("tipo", "Tipo", e.tipo).opcion(opciones(equipamiento::TIPOS.iter().copied())),
        campo("marca", "Marca", &e.marca),
        campo("modelo", "Modelo", &e.modelo),
        campo("compra", "Fecha de compra", mostrar_fecha(&e.fecha_compra)).ayuda("DD/MM/AAAA"),
        importe("precio", "Precio", e.precio),
        campo("partidos", "Partidos usados", e.partidos_usados),
        campo("estado", "Estado físico", e.estado_fisico)
            .opcion(opciones(equipamiento::ESTADOS.iter().copied())),
        campo("rating", "Rating", e.rating).escala(),
        casilla("activo", "Activo", e.activo),
        campo("notas", "Notas", &e.notas).largo(),
    ])
}

// --- Tiendas ----------------------------------------------------------------

pub struct Tiendas;

const FAVORITA: Accion = accion("favorito", "Favorita").fila();

fn tienda(cx: &Ctx, id: i64) -> Res<Tienda> {
    tiendas_service::listar(cx.db.conn())
        .txt()?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| "La tienda ya no existe".to_string())
}

impl Modulo for Tiendas {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let buscado = q.texto.to_lowercase();
        let favoritas = q.filtro("favorito") == "1";
        let filas = tiendas_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .filter(|t| !favoritas || t.favorito)
            .filter(|t| {
                [&t.nombre, &t.tipo, &t.productos]
                    .iter()
                    .any(|campo| campo.to_lowercase().contains(&buscado))
            })
            .map(|t| {
                fila![t.id; t.nombre, t.tipo, t.productos, t.rango_precio, t.tiene_envio,
                    Celda::con_orden(if t.favorito { "★" } else { "" }, u8::from(t.favorito))]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 200.),
                col("Tipo", 130.),
                col("Productos", 260.),
                col("Precios", 130.),
                col("Envío", 80.),
                col("★", 50.),
            ],
            filas,
            filtros: vec![filtro(
                q,
                "favorito",
                "Favoritos",
                opciones([(1, "Solo favoritos")]),
            )],
            acciones: vec![CREAR, ABRIR_ENLACE, FAVORITA, EDITAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, _: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let t = tienda(cx, id)?;
        Ok(vec![
            titulo(&t.nombre),
            dato("Tipo", &t.tipo),
            dato("Sitio web", &t.url),
            dato("Teléfono", &t.telefono),
            dato("Instagram", &t.instagram),
            dato("Productos", &t.productos),
            dato("Precios", &t.rango_precio),
            dato("Envío", if t.tiene_envio { "Sí" } else { "No" }),
            dato("Notas", &t.notas),
        ])
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let t = match id {
            Some(id) => tienda(cx, id)?,
            None => tienda_vacia(),
        };
        Ok(vec![
            campo("nombre", "Nombre", &t.nombre),
            campo("tipo", "Tipo", &t.tipo),
            campo("url", "Sitio web", &t.url).ayuda("https://…"),
            campo("telefono", "Teléfono", &t.telefono),
            campo("instagram", "Instagram", &t.instagram),
            campo("precios", "Precios", &t.rango_precio),
            casilla("envio", "Tiene envío", t.tiene_envio),
            casilla("favorito", "Favorita", t.favorito),
            campo("productos", "Productos", &t.productos).largo(),
            campo("notas", "Notas", &t.notas).largo(),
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
                let t = Tienda {
                    id: id.unwrap_or(0),
                    nombre: v.s("nombre"),
                    tipo: v.s("tipo"),
                    url: v.s("url"),
                    telefono: v.s("telefono"),
                    instagram: v.s("instagram"),
                    productos: v.s("productos"),
                    rango_precio: v.s("precios"),
                    tiene_envio: v.si("envio"),
                    favorito: v.si("favorito"),
                    notas: v.s("notas"),
                };
                if id.is_some() {
                    tiendas_service::actualizar(conn, &t).txt()?;
                } else {
                    tiendas_service::crear(conn, &t).txt()?;
                }
                hecho("Tienda guardada")
            }
            "favorito" => {
                let mut t = tienda(cx, exige(id)?)?;
                t.favorito = !t.favorito;
                tiendas_service::actualizar(conn, &t).txt()?;
                hecho("Estado actualizado")
            }
            "abrir" => abrir_url(&tienda(cx, exige(id)?)?.url),
            "eliminar" => {
                tiendas_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

const fn tienda_vacia() -> Tienda {
    Tienda {
        id: 0,
        nombre: String::new(),
        tipo: String::new(),
        url: String::new(),
        telefono: String::new(),
        instagram: String::new(),
        productos: String::new(),
        rango_precio: String::new(),
        tiene_envio: false,
        favorito: false,
        notas: String::new(),
    }
}

// --- Multimedia -------------------------------------------------------------

pub struct Media;

fn referencia(cx: &Ctx, id: i64) -> Res<MediaItem> {
    media_service::listar(cx.db.conn(), None)
        .txt()?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| "La referencia ya no existe".to_string())
}

impl Modulo for Media {
    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let buscado = q.texto.to_lowercase();
        let tipo = q.filtro("tipo");
        let filas = media_service::listar(cx.db.conn(), (!tipo.is_empty()).then_some(tipo))
            .txt()?
            .into_iter()
            .filter(|m| {
                m.titulo.to_lowercase().contains(&buscado)
                    || m.descripcion.to_lowercase().contains(&buscado)
            })
            .map(|m| {
                fila![m.id; m.tipo.label(), m.titulo, m.url, m.descripcion, mostrar_fecha(&m.fecha)]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Tipo", 100.).tr(),
                col("Título", 220.),
                col("Enlace", 280.),
                col("Descripción", 240.),
                col("Fecha", 120.),
            ],
            filas,
            filtros: vec![filtro(
                q,
                "tipo",
                "Tipo",
                opciones(TipoMedia::ALL.iter().map(|t| (t.as_str(), t.label()))),
            )],
            acciones: vec![CREAR, ABRIR_ENLACE, EDITAR, ELIMINAR],
            buscable: true,
            ..Contenido::default()
        })
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let m = match id {
            Some(id) => referencia(cx, id)?,
            None => MediaItem {
                id: 0,
                partido_id: None,
                tipo: TipoMedia::Video,
                titulo: String::new(),
                url: String::new(),
                descripcion: String::new(),
                fecha: String::new(),
            },
        };
        let mut partidos = vec![(String::new(), "Sin partido".to_string())];
        partidos.extend(lista_partidos(cx)?);
        Ok(vec![
            campo("titulo", "Título", &m.titulo),
            campo("tipo", "Tipo", m.tipo.as_str()).opcion(opciones(
                TipoMedia::ALL.iter().map(|t| (t.as_str(), t.label())),
            )),
            campo("url", "Enlace", &m.url).ayuda("https://…"),
            campo("partido", "Partido", opcional(m.partido_id)).opcion(partidos),
            campo("descripcion", "Descripción", &m.descripcion).largo(),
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
                let m = MediaItem {
                    id: id.unwrap_or(0),
                    partido_id: v.int_opc("partido")?,
                    tipo: TipoMedia::from_codigo(v.txt("tipo")),
                    titulo: v.s("titulo"),
                    url: v.s("url"),
                    descripcion: v.s("descripcion"),
                    fecha: String::new(),
                };
                if id.is_some() {
                    media_service::actualizar(conn, &m).txt()?;
                } else {
                    media_service::crear(conn, &m).txt()?;
                }
                hecho("Referencia guardada")
            }
            "abrir" => abrir_url(&referencia(cx, exige(id)?)?.url),
            "eliminar" => {
                media_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

// --- Amigos -----------------------------------------------------------------

pub struct Amigos;

impl Modulo for Amigos {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Amigos", "Ranking"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let conn = cx.db.conn();
        if q.pestana == 1 {
            return Ok(Contenido {
                columnas: vec![
                    col("Puesto", 80.).num(),
                    col("Nombre", 220.),
                    col("Goles", 90.).num(),
                    col("Asistencias", 110.).num(),
                    col("Partidos", 100.).num(),
                    col("Mejor rendimiento", 150.).num(),
                    col("Yo", 60.),
                ],
                filas: amigos_service::ranking(conn)
                    .txt()?
                    .into_iter()
                    .zip(1_i64..)
                    .map(|(r, n)| {
                        fila![n; n, r.nombre, r.goles, r.asistencias, r.partidos,
                            r.mejor_rendimiento, r.local]
                    })
                    .collect(),
                ..Contenido::default()
            });
        }
        let buscado = q.texto.to_lowercase();
        let filas = amigos_service::listar(conn)
            .txt()?
            .into_iter()
            .filter(|a| a.nombre.to_lowercase().contains(&buscado))
            .map(|a| {
                fila![a.id; a.nombre, a.posicion, a.goles, a.asistencias, a.partidos,
                    a.mejor_rendimiento]
            })
            .collect();
        Ok(Contenido {
            columnas: vec![
                col("Nombre", 200.),
                col("Posición", 140.),
                col("Goles", 90.).num(),
                col("Asistencias", 110.).num(),
                col("Partidos", 100.).num(),
                col("Mejor rendimiento", 150.).num(),
            ],
            filas,
            acciones: vec![CREAR, EDITAR, ELIMINAR],
            buscable: true,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        if q.pestana != 0 {
            return Ok(Vec::new());
        }
        Ok(informe(amigos_service::comparar(cx.db.conn(), id).txt()?))
    }

    fn formulario(&self, cx: &mut Ctx, _: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let a = amigos_service::listar(cx.db.conn())
            .txt()?
            .into_iter()
            .find(|a| Some(a.id) == id)
            .unwrap_or_else(|| Amigo {
                id: 0,
                nombre: String::new(),
                posicion: String::new(),
                goles: 0,
                asistencias: 0,
                partidos: 0,
                mejor_rendimiento: 0,
                notas: String::new(),
            });
        Ok(vec![
            campo("nombre", "Nombre", &a.nombre),
            campo("posicion", "Posición", &a.posicion),
            campo("goles", "Goles", a.goles),
            campo("asistencias", "Asistencias", a.asistencias),
            campo("partidos", "Partidos", a.partidos),
            campo("rendimiento", "Mejor rendimiento", a.mejor_rendimiento),
            campo("notas", "Notas", &a.notas).largo(),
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
                let a = Amigo {
                    id: id.unwrap_or(0),
                    nombre: v.s("nombre"),
                    posicion: v.s("posicion"),
                    goles: v.int("goles")?,
                    asistencias: v.int("asistencias")?,
                    partidos: v.int("partidos")?,
                    mejor_rendimiento: v.int("rendimiento")?,
                    notas: v.s("notas"),
                };
                if id.is_some() {
                    amigos_service::actualizar(conn, &a).txt()?;
                } else {
                    amigos_service::crear(conn, &a).txt()?;
                }
                hecho("Amigo guardado")
            }
            "eliminar" => {
                amigos_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            _ => no_disponible(),
        }
    }
}

// --- Resumen ----------------------------------------------------------------

pub struct Resumen;

/// Años con partidos, del más nuevo al más viejo.
fn elegir_anio(cx: &Ctx, q: &Consulta) -> Res<Filtro> {
    let anios = estadisticas_repo::por_anio(cx.db.conn()).txt()?;
    let lista = anios.into_iter().rev().map(|a| (a.clave.clone(), a.clave));
    Ok(selector(q, "anio", "Año", lista.collect()))
}

fn resumen_anual(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let filtro = elegir_anio(cx, q)?;
    let reporte = match filtro.valor.parse() {
        Ok(anio) => resumen_anual_service::generar(cx.db.conn(), anio).txt()?,
        Err(_) => None,
    };
    let Some(reporte) = reporte else {
        return Ok(solo_bloques(vec![texto(
            resumen_service::ServiceError::SinDatos.to_string(),
        )]));
    };
    Ok(Contenido {
        filtros: vec![filtro],
        acciones: vec![
            accion("html", "Exportar HTML"),
            accion("texto", "Exportar TXT"),
            accion("pdf", "Exportar PDF"),
        ],
        ..solo_bloques(informe(reporte))
    })
}

impl Modulo for Resumen {
    fn pestanas(&self) -> &'static [&'static str] {
        &["General", "Anual"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        if q.pestana == 1 {
            return resumen_anual(cx, q);
        }
        let datos = match resumen_service::generar(cx.db.conn()) {
            Ok(datos) => datos,
            Err(error @ resumen_service::ServiceError::SinDatos) => {
                return Ok(solo_bloques(vec![texto(error.to_string())]));
            }
            Err(error) => return Err(error.to_string()),
        };
        Ok(Contenido {
            tarjetas: vec![
                ("Partidos", datos.total_partidos.to_string()),
                ("Goles", datos.total_goles.to_string()),
                ("Asistencias", datos.total_asistencias.to_string()),
                ("Logros", datos.logros_total.to_string()),
            ],
            acciones: vec![
                accion("html", "Exportar HTML"),
                accion("markdown", "Exportar Markdown"),
                accion("texto", "Exportar TXT"),
                accion("pdf", "Exportar PDF"),
            ],
            ..solo_bloques(datos.to_text().lines().map(texto).collect())
        })
    }

    fn ejecutar(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        _: Option<i64>,
        _: &Valores,
    ) -> Res<Efecto> {
        let (conn, dir) = (cx.db.conn(), &cx.paths.export_dir);
        if q.pestana == 1 {
            let formato = match accion {
                "html" => resumen_anual_service::Formato::Html,
                "texto" => resumen_anual_service::Formato::Txt,
                "pdf" => resumen_anual_service::Formato::Pdf,
                _ => return no_disponible(),
            };
            let anio = elegir_anio(cx, q)?.valor.parse().txt()?;
            let ruta = resumen_anual_service::exportar(conn, anio, formato, dir)?;
            return Ok(efecto("Exportación lista").abrir(ruta));
        }
        let formato = match accion {
            "html" => ResumenFormato::Html,
            "markdown" => ResumenFormato::Markdown,
            "texto" => ResumenFormato::Texto,
            "pdf" => {
                let ruta = informe_service::exportar_pdf(conn, Some(cx.perfil), dir).txt()?;
                return Ok(efecto("Exportación lista").abrir(ruta));
            }
            _ => return no_disponible(),
        };
        let ruta = resumen_service::exportar(conn, formato, dir).txt()?;
        Ok(efecto("Exportación lista").abrir(ruta))
    }
}
