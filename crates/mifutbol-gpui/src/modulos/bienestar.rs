//! Bienestar: una pestaña por sección del núcleo, más asistente y análisis.

use std::path::Path;

use mifutbol_core::db::bienestar_repo;
use mifutbol_core::domain::bienestar::{Columna, Registro, Seccion, TipoDato};
use mifutbol_core::domain::dates;
use mifutbol_core::services::{bienestar_service, informe_service};

use super::finanzas::meses;
use super::{
    Accion, Bloque, CREAR, Campo, Consulta, Contenido, Ctx, EDITAR, ELIMINAR, Efecto, EnTexto,
    Fila, Modulo, Res, Valores, accion, bloque_imagen, campo, casilla, col, dato, efecto, exige,
    fila, hecho, informe, no_disponible, opciones, solo_bloques, texto, titulo,
};

pub struct Bienestar;

const SECCIONES: usize = Seccion::ALL.len();
const ASISTENTE: usize = SECCIONES;

const PESTANAS: [&str; SECCIONES + 2] = {
    let mut nombres = ["Análisis"; SECCIONES + 2];
    let mut i = 0;
    while i < SECCIONES {
        nombres[i] = Seccion::ALL[i].label();
        i += 1;
    }
    nombres[ASISTENTE] = "Asistente";
    nombres
};

const OMITIR: Accion = accion("omitir", "Marcar como omitido").fila();
const VER: Accion = accion("abrir", "Abrir archivo").fila();
const GUARDAR_RUTINA: Accion = accion("rutina", "Guardar recomendación");
const INFORME_MES: Accion = accion("informe_mes", "Informe mensual PDF").form();

/// La deriva el núcleo del archivo adjunto: no se pide en el formulario.
const DERIVADA: &str = "tipo_archivo";

fn seccion(q: &Consulta) -> Option<Seccion> {
    Seccion::ALL.get(q.pestana).copied()
}

fn registro(cx: &Ctx, seccion: Seccion, id: i64) -> Res<Registro> {
    bienestar_service::listar(cx.db.conn(), seccion)
        .txt()?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "El registro ya no existe".to_string())
}

const fn ancho(tipo: TipoDato) -> f32 {
    match tipo {
        TipoDato::Fecha | TipoDato::Booleano => 110.,
        TipoDato::Entero(..) | TipoDato::Decimal(..) | TipoDato::Opcion(_) => 140.,
        TipoDato::Texto(_) | TipoDato::Referencia(_) | TipoDato::Archivo => 220.,
    }
}

fn campo_de(cx: &Ctx, columna: &Columna, valor: &str) -> Res<Campo> {
    let base = campo(columna.clave, columna.etiqueta, valor);
    Ok(match columna.tipo {
        TipoDato::Fecha => base.ayuda("DD/MM/AAAA; vacía: hoy"),
        TipoDato::Entero(min, max) if max - min <= 10 => {
            let actual = if valor.is_empty() {
                min.to_string()
            } else {
                valor.to_string()
            };
            campo(columna.clave, columna.etiqueta, actual)
                .opcion(opciones((min..=max).map(|n| (n, n))))
        }
        TipoDato::Booleano => casilla(columna.clave, columna.etiqueta, valor == "Sí"),
        TipoDato::Opcion(lista) => {
            let actual = if valor.is_empty() { lista[0] } else { valor };
            campo(columna.clave, columna.etiqueta, actual)
                .opcion(opciones(lista.iter().map(|o| (o, o))))
        }
        TipoDato::Texto(max) if max >= 240 => base.largo(),
        TipoDato::Referencia(referencia) => {
            let lista = bienestar_repo::opciones(cx.db.conn(), referencia).txt()?;
            let actual = if valor.is_empty() {
                lista.first().map_or("", |(id, _)| id)
            } else {
                valor
            };
            campo(columna.clave, columna.etiqueta, actual).opcion(lista.clone())
        }
        TipoDato::Archivo => base.archivo(),
        TipoDato::Entero(..) | TipoDato::Decimal(..) | TipoDato::Texto(_) => base,
    })
}

impl Modulo for Bienestar {
    fn pestanas(&self) -> &'static [&'static str] {
        &PESTANAS
    }

    fn cargar(&self, cx: &mut Ctx, q: &Consulta) -> Res<Contenido> {
        let Some(seccion) = seccion(q) else {
            return if q.pestana == ASISTENTE {
                asistente(cx)
            } else {
                Ok(Contenido {
                    acciones: vec![INFORME_MES],
                    ..solo_bloques(informe(bienestar_service::analisis(cx.db.conn()).txt()?))
                })
            };
        };
        let visibles = seccion.columnas_listado();
        let filas: Vec<Fila> = bienestar_service::listar(cx.db.conn(), seccion)
            .txt()?
            .into_iter()
            .map(|r| Fila {
                id: r.id,
                celdas: r
                    .vista
                    .into_iter()
                    .zip(seccion.columnas())
                    .take(visibles)
                    .map(|(valor, columna)| celda(columna.tipo, valor))
                    .collect(),
            })
            .collect();
        // La ficha de salud es única: se edita, no se repite ni se elimina.
        let unica = seccion == Seccion::Salud && !filas.is_empty();
        let mut acciones = if unica { Vec::new() } else { vec![CREAR] };
        if seccion == Seccion::Entrenamientos {
            acciones.push(OMITIR);
        }
        if seccion.columna_archivo().is_some() {
            acciones.push(VER);
        }
        acciones.push(EDITAR);
        if !unica {
            acciones.push(ELIMINAR);
        }
        Ok(Contenido {
            columnas: seccion
                .columnas()
                .iter()
                .take(visibles)
                .map(|c| {
                    let columna = col(c.etiqueta, ancho(c.tipo));
                    match c.tipo {
                        TipoDato::Booleano | TipoDato::Opcion(_) => columna.tr(),
                        TipoDato::Entero(..) | TipoDato::Decimal(..) => columna.num(),
                        _ => columna,
                    }
                })
                .collect(),
            filas,
            acciones,
            ficha: true,
            ..Contenido::default()
        })
    }

    fn detalle(&self, cx: &mut Ctx, q: &Consulta, id: i64) -> Res<Vec<Bloque>> {
        let Some(seccion) = seccion(q) else {
            return Ok(Vec::new());
        };
        let r = registro(cx, seccion, id)?;
        let mut bloques = Vec::new();
        if let Some(ruta) = seccion.columna_archivo().map(|i| &r.valores[i])
            && bienestar_service::es_imagen(ruta)
        {
            bloques.extend(bloque_imagen(cx, ruta));
        }
        bloques.extend(
            seccion
                .columnas()
                .iter()
                .zip(&r.vista)
                .filter(|(_, valor)| !valor.is_empty())
                .map(|(columna, valor)| dato(columna.etiqueta, valor)),
        );
        Ok(bloques)
    }

    fn formulario(&self, cx: &mut Ctx, q: &Consulta, _: &str, id: Option<i64>) -> Res<Vec<Campo>> {
        let Some(seccion) = seccion(q) else {
            let lista = meses();
            return Ok(vec![campo("mes", "Mes", &lista[0].0).opcion(lista.clone())]);
        };
        let valores = match id {
            Some(id) => registro(cx, seccion, id)?.valores,
            None => seccion
                .columnas()
                .iter()
                .map(|c| match c.tipo {
                    TipoDato::Fecha => dates::display_date(dates::today()),
                    _ => String::new(),
                })
                .collect(),
        };
        seccion
            .columnas()
            .iter()
            .zip(&valores)
            .filter(|(columna, _)| columna.clave != DERIVADA)
            .map(|(columna, valor)| campo_de(cx, columna, valor))
            .collect()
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
        match (seccion(q), accion) {
            (Some(seccion), "crear" | "editar") => {
                let mut textos: Vec<String> = seccion
                    .columnas()
                    .iter()
                    .map(|c| match c.tipo {
                        TipoDato::Booleano => if v.si(c.clave) { "Sí" } else { "No" }.to_string(),
                        _ => v.s(c.clave),
                    })
                    .collect();
                bienestar_service::adjuntar(seccion, &mut textos, &cx.paths.images_dir).txt()?;
                bienestar_service::guardar(conn, seccion, id, &textos, dates::today()).txt()?;
                hecho("Registro guardado")
            }
            (Some(seccion), "eliminar") => {
                bienestar_service::eliminar(conn, seccion, exige(id)?).txt()?;
                hecho("Registro eliminado")
            }
            (Some(Seccion::Entrenamientos), "omitir") => {
                bienestar_service::alternar_omitido(conn, exige(id)?).txt()?;
                hecho("Estado actualizado")
            }
            (Some(seccion), "abrir") => {
                let r = registro(cx, seccion, exige(id)?)?;
                let ruta = seccion
                    .columna_archivo()
                    .map(|i| r.valores[i].clone())
                    .unwrap_or_default();
                let base: &Path = cx.paths.adjuntos_dir();
                // Solo se usa su validación: la ruta debe quedar dentro de `Imagenes/`.
                bienestar_service::comando_abrir(base, &ruta).txt()?;
                Ok(Efecto::default().abrir(base.join(ruta.trim())))
            }
            (None, "rutina") => {
                let hoy = dates::today();
                let resultado = bienestar_service::asistente(conn, hoy).txt()?;
                bienestar_service::guardar_recomendacion(conn, hoy, &resultado).txt()?;
                hecho("Recomendación guardada")
            }
            (None, "informe_mes") => {
                let ruta = informe_service::exportar_bienestar_mes(
                    conn,
                    v.txt("mes"),
                    Some(cx.perfil),
                    &cx.paths.export_dir,
                )
                .txt()?;
                Ok(efecto("Reporte generado").abrir(ruta))
            }
            _ => no_disponible(),
        }
    }
}

fn celda(tipo: TipoDato, valor: String) -> super::Celda {
    match tipo {
        TipoDato::Entero(..) | TipoDato::Decimal(..) => match valor.parse::<f64>() {
            Ok(numero) => super::Celda::con_orden(valor, numero),
            Err(_) => valor.into(),
        },
        TipoDato::Fecha => {
            dates::parse_date(&valor).map_or_else(|| valor.into(), super::celda_fecha)
        }
        _ => valor.into(),
    }
}

#[allow(clippy::cast_precision_loss)]
fn asistente(cx: &Ctx) -> Res<Contenido> {
    let conn = cx.db.conn();
    let a = bienestar_service::asistente(conn, dates::today()).txt()?;
    let parciales = [
        "Rendimiento",
        "Hábitos",
        "Nutrición",
        "Mental",
        "Entrenamiento",
    ]
    .into_iter()
    .zip(a.parciales)
    .map(|(nombre, valor)| (nombre.to_string(), valor as f64))
    .collect();
    let mut bloques = vec![Bloque::Escala(parciales, 100.0), titulo("Resumen")];
    bloques.extend(a.resumen.lines().map(texto));
    bloques.push(titulo("Rutina sugerida"));
    bloques.extend(a.rutina.lines().map(texto));
    bloques.extend(a.alerta_intensidad.map(texto));
    let filas = bienestar_service::recomendaciones(conn)
        .txt()?
        .into_iter()
        .zip(1..)
        .map(|(r, n)| fila![n; r.fecha, r.resumen])
        .collect();
    Ok(Contenido {
        tarjetas: vec![
            ("Preparación", format!("{} / 100", a.preparacion)),
            ("Riesgo", format!("{} / 100", a.riesgo)),
        ],
        columnas: vec![col("Fecha", 120.), col("Recomendaciones guardadas", 720.)],
        filas,
        acciones: vec![GUARDAR_RUTINA],
        ..solo_bloques(bloques)
    })
}
