//! Financiamiento: movimientos, categorías y presupuesto mensual.

use mifutbol_core::domain::{
    AlertaPresupuesto, CategoriaFinanciera, Cents, FinanciamientoFilter, PresupuestoMensual,
    TipoTransaccion, TransaccionFinanciera, dates,
};
use mifutbol_core::services::financiamiento_service;

use super::partidos::lista_partidos;
use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Modulo, Opciones, Res, Valores, accion, campo, casilla, celda_fecha, col, dato, exige, fila,
    filtro, hecho, importe, no_disponible, opcional, opciones, selector, solo_bloques, texto,
};

pub struct Finanzas;

const PRESUPUESTO: Accion = accion("presupuesto", "Definir presupuesto").form();

/// Mes actual, los once anteriores y el próximo, como `AAAA-MM`.
pub(super) fn meses() -> Opciones {
    let hoy = dates::today();
    let (anio, mes) = (i32::from(hoy.year()), i32::from(hoy.month()));
    (0..12)
        .chain([-1])
        .map(|atras| {
            let total = anio * 12 + mes - 1 - atras;
            let clave = format!(
                "{:04}-{:02}",
                total.div_euclid(12),
                total.rem_euclid(12) + 1
            );
            (clave.clone(), clave)
        })
        .collect()
}

fn categorias() -> Opciones {
    opciones(
        CategoriaFinanciera::ALL
            .iter()
            .map(|c| (c.as_i64(), c.label())),
    )
}

fn tipos() -> Opciones {
    opciones(TipoTransaccion::ALL.iter().map(|t| (t.as_i64(), t.label())))
}

impl Modulo for Finanzas {
    fn pestanas(&self) -> &'static [&'static str] {
        &["Movimientos", "Por categoría", "Presupuesto"]
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        match q.pestana {
            1 => por_categoria(cx),
            2 => presupuesto(cx, q),
            _ => movimientos(cx, q),
        }
    }

    fn formulario(
        &self,
        cx: &mut Ctx,
        q: &Consulta,
        accion: &str,
        id: Option<i64>,
    ) -> Res<Vec<Campo>> {
        let conn = cx.db.conn();
        if accion == "presupuesto" {
            let mes = mes_elegido(q);
            let actual = financiamiento_service::presupuesto(conn, &mes)
                .txt()?
                .map(|vista| vista.presupuesto);
            let (total, limite, alertas) = actual.map_or((Cents::ZERO, Cents::ZERO, true), |p| {
                (p.presupuesto_total, p.limite_gasto, p.alertas_habilitadas)
            });
            return Ok(vec![
                campo("mes", "Mes", mes).opcion(meses()),
                importe("total", "Presupuesto total", total),
                importe("limite", "Límite de gasto", limite),
                casilla("alertas", "Avisar al superar el límite", alertas),
            ]);
        }
        let t = match id {
            Some(id) => financiamiento_service::obtener(conn, id).txt()?,
            None => vacia(),
        };
        let mut partidos = vec![(String::new(), "Sin partido".to_string())];
        partidos.extend(lista_partidos(cx)?);
        Ok(vec![
            campo("tipo", "Tipo", t.tipo.as_i64()).opcion(tipos()),
            campo("categoria", "Categoría", t.categoria.as_i64()).opcion(categorias()),
            campo("fecha", "Fecha", dates::display_date(t.fecha)).ayuda("DD/MM/AAAA"),
            importe("monto", "Monto", t.monto),
            campo("descripcion", "Descripción", &t.descripcion),
            campo("item", "Artículo", &t.item_especifico),
            campo("partido", "Partido", opcional(t.partido_id)).opcion(partidos),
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
                let mut t = TransaccionFinanciera {
                    id: id.unwrap_or(0),
                    fecha: v.fecha("fecha")?,
                    tipo: v.codigo("tipo", TipoTransaccion::from_i64)?,
                    categoria: v.codigo("categoria", CategoriaFinanciera::from_i64)?,
                    descripcion: v.s("descripcion"),
                    monto: v.plata("monto")?,
                    item_especifico: v.s("item"),
                    partido_id: v.int_opc("partido")?,
                };
                if id.is_some() {
                    financiamiento_service::actualizar(conn, &t).txt()?;
                } else {
                    financiamiento_service::crear(conn, &mut t).txt()?;
                }
                hecho("Movimiento guardado")
            }
            "eliminar" => {
                financiamiento_service::eliminar(conn, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            "presupuesto" => {
                let mes = v.s("mes");
                let hoy = dates::today();
                financiamiento_service::guardar_presupuesto(
                    conn,
                    &PresupuestoMensual {
                        id: 0,
                        mes_anio: mes.clone(),
                        presupuesto_total: v.plata("total")?,
                        limite_gasto: v.plata("limite")?,
                        alertas_habilitadas: v.si("alertas"),
                        fecha_creacion: hoy,
                        fecha_modificacion: hoy,
                    },
                )
                .txt()?;
                Ok(super::efecto("Presupuesto guardado").filtro("mes", mes))
            }
            _ => no_disponible(),
        }
    }
}

fn mes_elegido(q: &Consulta) -> String {
    selector(q, "mes", "Mes", meses()).valor
}

fn movimientos(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let conn = cx.db.conn();
    let hoy = dates::today();
    let desde = match q.filtro("periodo") {
        "mes" => dates::fecha(i32::from(hoy.year()), hoy.month().unsigned_abs().into(), 1),
        "anio" => dates::fecha(i32::from(hoy.year()), 1, 1),
        _ => None,
    };
    let criterio = FinanciamientoFilter {
        tipo: q.id("tipo").and_then(|c| TipoTransaccion::from_i64(c).ok()),
        categoria: q
            .id("categoria")
            .and_then(|c| CategoriaFinanciera::from_i64(c).ok()),
        desde,
        hasta: None,
        texto: q.texto.clone(),
    };
    let resumen = financiamiento_service::resumen(conn, &criterio).txt()?;
    let filas = financiamiento_service::listar(conn, &criterio).txt()?;
    Ok(Contenido {
        columnas: vec![
            col("Fecha", 110.),
            col("Tipo", 90.).tr(),
            col("Categoría", 130.).tr(),
            col("Descripción", 260.),
            col("Artículo", 160.),
            col("Monto", 130.).num(),
        ],
        filas: filas
            .into_iter()
            .map(|t| {
                fila![t.id; celda_fecha(t.fecha), t.tipo.label(), t.categoria.label(),
                    t.descripcion, t.item_especifico, t.monto]
            })
            .collect(),
        tarjetas: vec![
            ("Ingresos", resumen.ingresos.display_ars()),
            ("Gastos", resumen.gastos.display_ars()),
            ("Balance", resumen.balance.display_ars()),
        ],
        filtros: vec![
            filtro(q, "tipo", "Tipo", tipos()),
            filtro(q, "categoria", "Categoría", categorias()),
            filtro(
                q,
                "periodo",
                "Período",
                opciones([("mes", "Este mes"), ("anio", "Este año")]),
            ),
        ],
        acciones: vec![CREAR, EDITAR, ELIMINAR],
        buscable: true,
        ..Contenido::default()
    })
}

#[allow(clippy::cast_precision_loss)]
fn por_categoria(cx: &Ctx) -> Res<Contenido> {
    let totales = financiamiento_service::por_categoria(cx.db.conn()).txt()?;
    let barras = totales
        .iter()
        .map(|t| (t.categoria.label().to_string(), t.total.0 as f64 / 100.0))
        .collect();
    Ok(Contenido {
        columnas: vec![
            col("Categoría", 200.).tr(),
            col("Movimientos", 130.).num(),
            col("Total", 160.).num(),
        ],
        filas: totales
            .iter()
            .map(|t| fila![t.categoria.as_i64(); t.categoria.label(), t.cantidad, t.total])
            .collect(),
        bloques: vec![Bloque::Barras(barras)],
        ..Contenido::default()
    })
}

#[allow(clippy::cast_precision_loss)]
fn presupuesto(cx: &Ctx, q: &Consulta) -> Res<Contenido> {
    let mes = selector(q, "mes", "Mes", meses());
    let vista = financiamiento_service::presupuesto(cx.db.conn(), &mes.valor).txt()?;
    let bloques = match vista {
        Some(vista) => {
            let pesos = |valor: Cents| valor.0 as f64 / 100.0;
            vec![
                dato(
                    "Presupuesto total",
                    vista.presupuesto.presupuesto_total.display_ars(),
                ),
                dato(
                    "Límite de gasto",
                    vista.presupuesto.limite_gasto.display_ars(),
                ),
                dato("Gasto real", vista.gasto_real.display_ars()),
                dato(
                    "Estado",
                    if vista.presupuesto.alertas_habilitadas {
                        vista.alerta
                    } else {
                        AlertaPresupuesto::Ok
                    }
                    .label(),
                ),
                Bloque::Barras(vec![
                    ("Gasto real".to_string(), pesos(vista.gasto_real)),
                    (
                        "Límite de gasto".to_string(),
                        pesos(vista.presupuesto.limite_gasto),
                    ),
                    (
                        "Presupuesto total".to_string(),
                        pesos(vista.presupuesto.presupuesto_total),
                    ),
                ]),
            ]
        }
        None => vec![
            texto("Sin presupuesto definido para este mes"),
            dato(
                "Gasto real",
                financiamiento_service::gasto_mes(cx.db.conn(), &mes.valor)
                    .txt()?
                    .display_ars(),
            ),
        ],
    };
    Ok(Contenido {
        filtros: vec![mes],
        acciones: vec![PRESUPUESTO],
        ..solo_bloques(bloques)
    })
}

fn vacia() -> TransaccionFinanciera {
    TransaccionFinanciera {
        id: 0,
        fecha: dates::today(),
        tipo: TipoTransaccion::Gasto,
        categoria: CategoriaFinanciera::Otros,
        descripcion: String::new(),
        monto: Cents::ZERO,
        item_especifico: String::new(),
        partido_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::meses;

    #[test]
    fn los_meses_empiezan_en_el_actual_y_son_validos() {
        let lista = meses();
        assert_eq!(lista.len(), 13);
        assert_eq!(
            lista[0].0,
            mifutbol_core::services::financiamiento_service::mes_actual()
        );
        for (mes, _) in lista {
            mifutbol_core::services::financiamiento_service::validar_mes(&mes).unwrap();
        }
    }
}
