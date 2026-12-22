//! "Resumen Anual" de `resumen_compartible.c`: totales, meses, destacados,
//! lesiones y comparación con el año anterior, en TXT, HTML o PDF.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::db::DbError;
use crate::db::resumen_repo::{self, PartidoAnual};
use crate::domain::analisis::MESES;
use crate::domain::dates;
use crate::domain::reporte::Reporte;

/// Formatos de exportación (`generar_resumen_anio_*` de C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    /// Texto plano.
    Txt,
    /// Página HTML.
    Html,
    /// Documento PDF.
    Pdf,
}

/// Sumas de un mes o de un año.
#[derive(Debug, Clone, Copy, Default)]
struct Totales {
    partidos: i64,
    goles: i64,
    asistencias: i64,
    /// Victorias, empates y derrotas.
    ved: [i64; 3],
    con_rendimiento: i64,
    rendimiento: i64,
}

impl Totales {
    fn de<'a>(partidos: impl IntoIterator<Item = &'a PartidoAnual>) -> Self {
        let mut t = Self::default();
        for p in partidos {
            t.partidos += 1;
            t.goles += p.goles;
            t.asistencias += p.asistencias;
            if let Some(cuenta) = usize::try_from(p.resultado - 1)
                .ok()
                .and_then(|indice| t.ved.get_mut(indice))
            {
                *cuenta += 1;
            }
            if p.rendimiento > 0 {
                t.con_rendimiento += 1;
                t.rendimiento += p.rendimiento;
            }
        }
        t
    }

    /// Promedio de los partidos que tienen rendimiento cargado.
    fn promedio(&self) -> f64 {
        division(self.rendimiento, self.con_rendimiento)
    }

    /// Porcentaje de los puntos posibles (3 por victoria y 1 por empate).
    fn efectividad(&self) -> f64 {
        let [v, e, _] = self.ved;
        100.0 * division(v * 3 + e, self.ved.iter().sum::<i64>() * 3)
    }
}

fn division(a: i64, b: i64) -> f64 {
    if b == 0 { 0.0 } else { a as f64 / b as f64 }
}

/// Nombre más repetido, sus partidos y cuántos distintos hubo.
fn mas_usado<'a>(nombres: impl Iterator<Item = &'a str>) -> Option<(&'a str, usize, usize)> {
    let mut cuentas: Vec<(&str, usize)> = Vec::new();
    for nombre in nombres {
        match cuentas.iter_mut().find(|(otro, _)| *otro == nombre) {
            Some((_, cuenta)) => *cuenta += 1,
            None => cuentas.push((nombre, 1)),
        }
    }
    let distintos = cuentas.len();
    // Empata el que se usó primero, como C.
    let maximo = cuentas.iter().map(|(_, n)| *n).max()?;
    cuentas
        .into_iter()
        .find(|(_, n)| *n == maximo)
        .map(|(nombre, n)| (nombre, n, distintos))
}

/// Mes con mejor promedio entre los que tienen al menos 2 partidos con
/// rendimiento (o 1 si ninguno llega); empata el de más partidos.
fn mejor_mes(meses: &[Totales]) -> Option<usize> {
    let minimo = if meses.iter().any(|m| m.con_rendimiento >= 2) {
        2
    } else {
        1
    };
    let mut mejor: Option<usize> = None;
    for (i, m) in meses.iter().enumerate() {
        if m.con_rendimiento >= minimo
            && mejor.is_none_or(|j| {
                (m.promedio(), m.partidos) > (meses[j].promedio(), meses[j].partidos)
            })
        {
            mejor = Some(i);
        }
    }
    mejor
}

/// Arma el resumen de `anio`; `None` si no tiene partidos.
pub fn generar(conn: &Connection, anio: i64) -> Result<Option<Reporte>, DbError> {
    let partidos = resumen_repo::partidos_del_anio(conn, anio)?;
    if partidos.is_empty() {
        return Ok(None);
    }
    let t = Totales::de(&partidos);
    let mut r = Reporte::new(format!("Resumen anual {anio}"));
    r.linea(format!("Generado: {}", dates::ahora_fmt("%d/%m/%Y %H:%M")));

    r.seccion("Totales");
    r.linea(format!(
        "Partidos: {} · Goles: {} · Asistencias: {}",
        t.partidos, t.goles, t.asistencias
    ));
    r.linea(format!(
        "Goles y asistencias por partido: {:.2}",
        division(t.goles + t.asistencias, t.partidos)
    ));
    r.linea(format!(
        "Victorias: {} · Empates: {} · Derrotas: {} · Efectividad: {:.1}%",
        t.ved[0],
        t.ved[1],
        t.ved[2],
        t.efectividad()
    ));
    if t.con_rendimiento > 0 {
        r.linea(format!("Rendimiento promedio: {:.2}", t.promedio()));
    }
    let con_marcador: Vec<_> = partidos
        .iter()
        .filter(|p| p.goles_equipo >= 0 && p.goles_rival >= 0)
        .collect();
    if !con_marcador.is_empty() {
        r.linea(format!(
            "Marcador: {} a favor y {} en contra en {} partidos",
            con_marcador.iter().map(|p| p.goles_equipo).sum::<i64>(),
            con_marcador.iter().map(|p| p.goles_rival).sum::<i64>(),
            con_marcador.len()
        ));
    }

    let meses: Vec<Totales> = (1..=12)
        .map(|mes| Totales::de(partidos.iter().filter(|p| p.mes == mes)))
        .collect();
    r.seccion("Mes a mes");
    for (nombre, m) in MESES.iter().zip(&meses).filter(|(_, m)| m.partidos > 0) {
        let rendimiento = if m.con_rendimiento > 0 {
            format!(" · Rend {:.2}", m.promedio())
        } else {
            String::new()
        };
        r.linea(format!(
            "{nombre}: PJ {} · G {} · A {} · V/E/D {}/{}/{}{rendimiento}",
            m.partidos, m.goles, m.asistencias, m.ved[0], m.ved[1], m.ved[2]
        ));
    }

    r.seccion("Destacados");
    if let Some(i) = mejor_mes(&meses) {
        r.linea(format!(
            "Mejor mes: {} (rendimiento {:.2})",
            MESES[i],
            meses[i].promedio()
        ));
    }
    // `rev` para que, en un empate, `max_by_key` se quede con el primero.
    if let Some((i, ga)) = meses
        .iter()
        .map(|m| m.goles + m.asistencias)
        .enumerate()
        .rev()
        .max_by_key(|(_, ga)| *ga)
        .filter(|(_, ga)| *ga > 0)
    {
        r.linea(format!(
            "Mes más goleador: {} ({ga} goles y asistencias)",
            MESES[i]
        ));
    }
    // Sin rendimientos cargados queda el último partido, como C.
    if let Some(p) = partidos.iter().max_by_key(|p| p.rendimiento) {
        let fecha = dates::parse_datetime(&p.fecha_hora)
            .map_or_else(|| p.fecha_hora.clone(), dates::display_datetime);
        let rival = if p.rival.is_empty() {
            String::new()
        } else {
            format!(" vs {}", p.rival)
        };
        r.linea(format!(
            "Partido destacado: {fecha}{rival} en {} · G {} · A {} · Rend {}",
            p.cancha, p.goles, p.asistencias, p.rendimiento
        ));
    }
    for (etiqueta, uso) in [
        (
            "Cancha",
            mas_usado(partidos.iter().map(|p| p.cancha.as_str())),
        ),
        (
            "Camiseta",
            mas_usado(partidos.iter().map(|p| p.camiseta.as_str())),
        ),
    ] {
        if let Some((nombre, veces, distintas)) = uso {
            r.linea(format!(
                "{etiqueta} más usada: {nombre} ({veces} partidos; {distintas} distintas en el año)"
            ));
        }
    }

    let (lesiones, activas) = resumen_repo::lesiones_del_anio(conn, anio)?;
    r.seccion("Lesiones");
    r.linea(format!("En el año: {lesiones} · Siguen activas: {activas}"));

    let previo = Totales::de(&resumen_repo::partidos_del_anio(conn, anio - 1)?);
    if previo.partidos > 0 {
        r.seccion(&format!("Comparación con {}", anio - 1));
        for (nombre, antes, ahora) in [
            ("Partidos", previo.partidos, t.partidos),
            ("Goles", previo.goles, t.goles),
            ("Asistencias", previo.asistencias, t.asistencias),
        ] {
            r.linea(format!("{nombre}: {antes} → {ahora} ({:+})", ahora - antes));
        }
        for (nombre, antes, ahora) in [
            ("Efectividad", previo.efectividad(), t.efectividad()),
            ("Rendimiento", previo.promedio(), t.promedio()),
        ] {
            r.linea(format!(
                "{nombre}: {antes:.2} → {ahora:.2} ({:+.2})",
                ahora - antes
            ));
        }
    }
    Ok(Some(r))
}

/// Escribe `resumen_anual_<año>_<sello>` en `dir` y devuelve la ruta.
pub fn exportar(
    conn: &Connection,
    anio: i64,
    formato: Formato,
    dir: &Path,
) -> Result<PathBuf, String> {
    let reporte = generar(conn, anio)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("No hay partidos en {anio}"))?;
    let (extension, contenido) = match formato {
        Formato::Txt => ("txt", reporte.texto().into_bytes()),
        Formato::Html => ("html", reporte.html().into_bytes()),
        Formato::Pdf => ("pdf", reporte.pdf()),
    };
    let sello = dates::ahora_fmt("%Y%m%d_%H%M%S");
    let ruta = dir.join(format!("resumen_anual_{anio}_{sello}.{extension}"));
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&ruta, contenido))
        .map_err(|error| format!("No se pudo escribir el resumen: {error}"))?;
    Ok(ruta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn resume_un_anio_y_lo_compara_con_el_anterior() {
        let db = Database::open_in_memory().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO cancha (nombre) VALUES ('Sur'), ('Norte');
                 INSERT INTO camiseta (nombre) VALUES ('Titular');
                 INSERT INTO partido (cancha_id, camiseta_id, fecha_hora, goles, asistencias,
                                      resultado, rendimiento_general, goles_equipo, goles_rival)
                 VALUES (1, 1, '2025-12-31 23:00:00', 9, 0, 1, 10, -1, -1),
                        (1, 1, '2026-03-01 20:00:00', 3, 1, 1, 6, 5, 2),
                        (1, 1, '2026-03-08 20:00:00', 0, 0, 2, 8, 1, 1),
                        (2, 1, '2026-05-01 20:00:00', 1, 0, 3, 10, -1, -1),
                        (2, 1, '2026-06-01 20:00:00', 0, 0, 0, 0, -1, -1);
                 INSERT INTO lesion (jugador, tipo, descripcion, fecha, camiseta_id, estado)
                 VALUES ('Yo', 'Esguince', 'x', '2026-04-01', 1, 'ACTIVA'),
                        ('Yo', 'Corte', 'x', '2025-04-01', 1, 'ACTIVA');",
            )
            .unwrap();
        let texto = generar(db.conn(), 2026).unwrap().unwrap().texto();
        for esperado in [
            "Partidos: 4 · Goles: 4 · Asistencias: 1",
            "Victorias: 1 · Empates: 1 · Derrotas: 1 · Efectividad: 44.4%",
            "Rendimiento promedio: 8.00",
            "Marcador: 6 a favor y 3 en contra en 2 partidos",
            "Marzo: PJ 2 · G 3 · A 1 · V/E/D 1/1/0 · Rend 7.00",
            // Mayo promedia más, pero con un solo partido.
            "Mejor mes: Marzo",
            "Mes más goleador: Marzo (4 goles",
            "Partido destacado: 01/05/2026 20:00 en Norte · G 1",
            "Cancha más usada: Sur (2 partidos; 2 distintas",
            "En el año: 1 · Siguen activas: 1",
            "Comparación con 2025",
            "Goles: 9 → 4 (-5)",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        let anterior = generar(db.conn(), 2025).unwrap().unwrap().texto();
        assert!(!anterior.contains("Comparación"));
        assert!(generar(db.conn(), 2020).unwrap().is_none());

        let dir = tempfile::tempdir().unwrap();
        for (formato, inicio) in [
            (Formato::Txt, "Resumen anual 2026"),
            (Formato::Html, "<!doctype html>"),
            (Formato::Pdf, "%PDF-1.4"),
        ] {
            let ruta = exportar(db.conn(), 2026, formato, dir.path()).unwrap();
            assert!(std::fs::read(ruta).unwrap().starts_with(inicio.as_bytes()));
        }
        assert!(exportar(db.conn(), 2020, Formato::Txt, dir.path()).is_err());
    }
}
