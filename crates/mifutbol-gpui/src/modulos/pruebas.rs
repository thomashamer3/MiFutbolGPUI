//! Recorre todos los módulos como lo haría la pantalla: abrir cada pestaña,
//! cambiar filtros, crear, abrir la ficha, editar y eliminar.

use std::collections::BTreeSet;
use std::path::PathBuf;

use mifutbol_core::auth::ProfileStore;
use mifutbol_core::config::AppPaths;
use mifutbol_core::db::Database;
use mifutbol_core::domain::Module;
use mifutbol_core::domain::bienestar::{Seccion, TipoDato};

use super::{Bloque, Campo, Consulta, Contenido, Ctx, Modulo, Pide, Res, Tipo, Valores};
use super::{busqueda, de, exportar_listado, notificaciones};

struct Banco {
    raiz: PathBuf,
    paths: AppPaths,
    cuentas: ProfileStore,
    db: Database,
}

impl Banco {
    fn nuevo(nombre: &str) -> Self {
        let raiz = std::env::temp_dir().join(format!("mifutbol-{nombre}-{}", std::process::id()));
        std::fs::remove_dir_all(&raiz).ok();
        let paths = AppPaths::with_root(&raiz);
        paths.ensure_dirs().unwrap();
        let cuentas = ProfileStore::open(&paths.users_file).unwrap();
        Self {
            raiz,
            paths,
            cuentas,
            db: Database::open_in_memory().unwrap(),
        }
    }

    fn ctx(&mut self) -> Ctx<'_> {
        Ctx {
            db: &mut self.db,
            paths: &self.paths,
            perfil: "Ana",
            cuentas: Some(&self.cuentas),
        }
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.raiz).ok();
    }
}

fn todos() -> Vec<(String, &'static dyn Modulo)> {
    let mut lista: Vec<(String, &'static dyn Modulo)> = Module::ALL
        .iter()
        .map(|m| (m.label().to_string(), de(*m)))
        .collect();
    lista.push(("Notificaciones".into(), notificaciones()));
    lista.push(("Búsqueda".into(), busqueda()));
    lista
}

/// Carga una pestaña y, como la pantalla, adopta los filtros que devuelve.
fn abrir(modulo: &dyn Modulo, cx: &mut Ctx, q: &mut Consulta) -> Res<Contenido> {
    let contenido = modulo.cargar(cx, q)?;
    for f in &contenido.filtros {
        assert!(
            f.opciones.is_empty() || f.opciones.iter().any(|(valor, _)| *valor == f.valor),
            "filtro {} con un valor fuera de su lista",
            f.clave
        );
        q.fijar(f.clave, f.valor.clone());
    }
    for fila in &contenido.filas {
        assert_eq!(
            fila.celdas.len(),
            contenido.columnas.len(),
            "celdas por fila"
        );
    }
    Ok(contenido)
}

/// Valores que enviaría el formulario con `cambios` escritos por el usuario.
fn enviar(campos: &[Campo], cambios: &[(&str, &str)]) -> Valores {
    for (clave, _) in cambios {
        assert!(
            campos.iter().any(|c| c.clave == *clave),
            "no existe el campo {clave}"
        );
    }
    let valor = |campo: &Campo| {
        cambios
            .iter()
            .find(|(clave, _)| *clave == campo.clave)
            .map_or_else(|| campo.valor.clone(), |(_, valor)| (*valor).to_string())
    };
    let visible = |campo: &Campo| {
        campo.solo_si.is_none_or(|(clave, valores)| {
            campos
                .iter()
                .find(|otro| otro.clave == clave)
                .is_some_and(|otro| valores.contains(&valor(otro).as_str()))
        })
    };
    Valores(
        campos
            .iter()
            .filter(|campo| visible(campo))
            .map(|campo| {
                let valor = valor(campo);
                if let Tipo::Opcion(lista) = &campo.tipo {
                    assert!(
                        lista.iter().any(|(v, _)| *v == valor),
                        "campo {}: «{valor}» no está entre sus opciones",
                        campo.clave
                    );
                }
                (campo.clave, valor)
            })
            .collect(),
    )
}

fn intentar(
    cx: &mut Ctx,
    modulo: Module,
    pestana: usize,
    accion: &str,
    cambios: &[(&str, &str)],
) -> Res<()> {
    let m = de(modulo);
    let mut q = Consulta {
        pestana,
        ..Consulta::default()
    };
    abrir(m, cx, &mut q)
        .map(|contenido| contenido.filas.first().map(|fila| fila.id))
        .map(|id| id.filter(|_| accion == "editar"))
        .and_then(|id| {
            let campos = m.formulario(cx, &q, accion, id)?;
            m.ejecutar(cx, &q, accion, id, &enviar(&campos, cambios))
        })
        .map(|_| ())
        .map_err(|e| format!("{modulo:?}/{pestana} {accion}: {e}"))
}

/// Un registro de cada tipo, creado desde su formulario.
pub fn sembrar(cx: &mut Ctx) {
    use Module as M;
    let mut errores = Vec::new();
    let mut crear = |cx: &mut Ctx, modulo, pestana, accion: &str, cambios: &[(&str, &str)]| {
        errores.extend(intentar(cx, modulo, pestana, accion, cambios).err());
    };
    crear(
        cx,
        M::Canchas,
        0,
        "crear",
        &[
            ("nombre", "Potrero"),
            ("apertura", "09:00"),
            ("cierre", "23:30"),
        ],
    );
    crear(
        cx,
        M::Camisetas,
        0,
        "crear",
        &[("nombre", "Titular"), ("costo", "1500,50")],
    );
    crear(
        cx,
        M::Camisetas,
        0,
        "crear",
        &[
            ("nombre", "Suplente"),
            ("regalo", "1"),
            ("regalo_de", "Tía"),
        ],
    );
    crear(cx, M::Botines, 0, "crear", &[("nombre", "Rayo")]);
    crear(cx, M::Equipos, 0, "crear", &[("nombre", "Rojos")]);
    crear(
        cx,
        M::Equipos,
        1,
        "crear",
        &[("nombre", "Leo"), ("numero", "10")],
    );
    crear(
        cx,
        M::Equipos,
        1,
        "crear",
        &[
            ("nombre", "Dibu"),
            ("numero", "1"),
            ("nacimiento", "02/09/1992"),
        ],
    );
    crear(cx, M::Equipos, 0, "crear", &[("nombre", "Azules")]);
    crear(
        cx,
        M::Partidos,
        0,
        "crear",
        &[
            ("goles", "2"),
            ("asistencias", "1"),
            ("rival", "Los Pibes"),
            ("goles_equipo", "3"),
            ("goles_rival", "1"),
            ("precio", "4000"),
            ("tags", "liga, noche"),
        ],
    );
    crear(
        cx,
        M::Partidos,
        0,
        "crear",
        &[
            ("goles", "0"),
            ("goles_equipo", "0"),
            ("goles_rival", "0"),
            ("fecha", "05/03/2026 21:30"),
        ],
    );
    crear(
        cx,
        M::Lesiones,
        0,
        "crear",
        &[
            ("jugador", "Leo"),
            ("tipo", "Esguince"),
            ("descripcion", "Tobillo"),
        ],
    );
    crear(
        cx,
        M::Recordatorios,
        0,
        "crear",
        &[
            ("titulo", "Entrenar"),
            ("hora", "19:00"),
            ("tematica", "Físico"),
        ],
    );
    crear(
        cx,
        M::Financiamiento,
        0,
        "crear",
        &[("monto", "1500,50"), ("descripcion", "Cuota")],
    );
    crear(
        cx,
        M::Financiamiento,
        0,
        "presupuesto",
        &[("total", "5000"), ("limite", "4000")],
    );
    crear(cx, M::Torneos, 0, "crear", &[("nombre", "Copa")]);
    crear(cx, M::Temporadas, 0, "crear", &[("nombre", "Apertura")]);
    crear(cx, M::Temporadas, 0, "crear", &[("nombre", "Clausura")]);
    crear(
        cx,
        M::Analisis,
        3,
        "crear",
        &[("partidos", "3"), ("victorias", "2"), ("goles", "4")],
    );
    let foto = cx.paths.data_dir.join("foto.png");
    std::fs::write(&foto, "no es una imagen, pero se guarda igual").unwrap();
    let foto = foto.display().to_string();
    for (pestana, seccion) in Seccion::ALL.iter().enumerate() {
        let cambios: Vec<(&str, String)> = seccion
            .columnas()
            .iter()
            .filter_map(|c| match c.tipo {
                TipoDato::Texto(_) if c.clave != "tipo_archivo" => Some((c.clave, "Dato".into())),
                TipoDato::Entero(min, max) if max - min > 10 => {
                    Some((c.clave, (min + 1).to_string()))
                }
                TipoDato::Decimal(min, _) => Some((c.clave, format!("{}", min + 1.0))),
                TipoDato::Archivo => Some((c.clave, foto.clone())),
                _ => None,
            })
            .collect();
        let cambios: Vec<(&str, &str)> = cambios.iter().map(|(c, v)| (*c, v.as_str())).collect();
        // La ficha de salud viene con la base: solo se edita.
        let accion = if *seccion == Seccion::Salud {
            "editar"
        } else {
            "crear"
        };
        crear(cx, M::Bienestar, pestana, accion, &cambios);
    }
    crear(
        cx,
        M::Carrera,
        1,
        "identidad",
        &[("nombre", "Ana"), ("edad", "27"), ("altura", "170,5")],
    );
    crear(cx, M::Carrera, 2, "crear", &[("tipo", "Primer gol")]);
    crear(cx, M::Progresion, 1, "crear", &[("nombre", "Fuerza")]);
    crear(cx, M::Progresion, 0, "crear", &[]);
    crear(
        cx,
        M::Colecciones,
        0,
        "crear",
        &[
            ("nombre", "Guantes"),
            ("valor", "12,5"),
            ("compra", "01/02/2026"),
        ],
    );
    crear(cx, M::Colecciones, 1, "crear", &[("nombre", "Favoritas")]);
    crear(cx, M::Colecciones, 2, "agregar", &[]);
    crear(
        cx,
        M::Colecciones,
        3,
        "crear",
        &[
            ("marca", "Reusch"),
            ("modelo", "Attrakt"),
            ("precio", "99,90"),
        ],
    );
    crear(
        cx,
        M::Tiendas,
        0,
        "crear",
        &[("nombre", "Golazo"), ("url", "https://example.com")],
    );
    crear(
        cx,
        M::Media,
        0,
        "crear",
        &[("titulo", "Resumen"), ("url", "https://example.com/v")],
    );
    crear(
        cx,
        M::Amigos,
        0,
        "crear",
        &[("nombre", "Beto"), ("goles", "3"), ("partidos", "2")],
    );
    assert!(errores.is_empty(), "{errores:#?}");
}

/// Abre cada pestaña de cada módulo, sola y con cada opción de cada filtro.
fn recorrer(cx: &mut Ctx, mut visitar: impl FnMut(&str, usize, &'static dyn Modulo, &Contenido)) {
    for (nombre, modulo) in todos() {
        for pestana in 0..modulo.pestanas().len() {
            let mut q = Consulta {
                pestana,
                ..Consulta::default()
            };
            let contenido =
                abrir(modulo, cx, &mut q).unwrap_or_else(|e| panic!("{nombre}/{pestana}: {e}"));
            for f in &contenido.filtros {
                for (valor, _) in &f.opciones {
                    let mut con_filtro = q.clone();
                    con_filtro.fijar(f.clave, valor.clone());
                    abrir(modulo, cx, &mut con_filtro)
                        .unwrap_or_else(|e| panic!("{nombre}/{pestana} {}={valor}: {e}", f.clave));
                }
            }
            if contenido.buscable {
                q.texto = "a%_'".into();
                abrir(modulo, cx, &mut q)
                    .unwrap_or_else(|e| panic!("{nombre}/{pestana} búsqueda: {e}"));
            }
            visitar(&nombre, pestana, modulo, &contenido);
        }
    }
}

#[test]
fn todo_modulo_abre_sin_datos() {
    let mut banco = Banco::nuevo("vacio");
    let mut pantallas = 0;
    recorrer(&mut banco.ctx(), |_, _, _, _| pantallas += 1);
    assert!(pantallas > Module::ALL.len());
}

#[test]
fn todo_modulo_muestra_edita_y_elimina_sus_datos() {
    let mut banco = Banco::nuevo("datos");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    recorrer(&mut cx, |_, _, _, _| {});

    for (nombre, modulo) in todos() {
        for pestana in 0..modulo.pestanas().len() {
            let lugar = format!("{nombre}/{pestana}");
            let mut q = Consulta {
                pestana,
                ..Consulta::default()
            };
            let antes = abrir(modulo, &mut cx, &mut q).unwrap();
            let Some(id) = antes.filas.first().map(|fila| fila.id) else {
                continue;
            };
            if antes.ficha {
                modulo
                    .detalle(&mut cx, &q, id)
                    .unwrap_or_else(|e| panic!("{lugar} ficha: {e}"));
            }
            exportar_listado(modulo, &mut cx, &q, &nombre)
                .unwrap_or_else(|e| panic!("{lugar} exportar: {e}"));
            // Guardar sin tocar nada no puede cambiar el registro.
            if antes
                .acciones
                .iter()
                .any(|a| a.clave == "editar" && a.pide == Pide::Formulario)
            {
                let campos = modulo
                    .formulario(&mut cx, &q, "editar", Some(id))
                    .unwrap_or_else(|e| panic!("{lugar} formulario: {e}"));
                modulo
                    .ejecutar(&mut cx, &q, "editar", Some(id), &enviar(&campos, &[]))
                    .unwrap_or_else(|e| panic!("{lugar} editar: {e}"));
                let despues = abrir(modulo, &mut cx, &mut q).unwrap();
                assert_eq!(
                    despues.filas, antes.filas,
                    "{lugar}: editar sin cambios alteró datos"
                );
            }
        }
    }

    for (nombre, modulo) in todos() {
        for pestana in 0..modulo.pestanas().len() {
            let mut q = Consulta {
                pestana,
                ..Consulta::default()
            };
            let antes = abrir(modulo, &mut cx, &mut q).unwrap();
            let Some(id) = antes.filas.first().map(|fila| fila.id) else {
                continue;
            };
            if antes.acciones.iter().any(|a| a.clave == "eliminar") {
                let efecto = modulo
                    .ejecutar(&mut cx, &q, "eliminar", Some(id), &Valores::default())
                    .unwrap_or_else(|e| panic!("{nombre}/{pestana} eliminar: {e}"));
                let despues = abrir(modulo, &mut cx, &mut q).unwrap();
                // Lo que tiene historial se desactiva; el resto desaparece.
                let desactivado = efecto.mensaje.starts_with("Tiene historial");
                let sigue = despues.filas.iter().any(|fila| fila.id == id);
                assert_eq!(sigue, desactivado, "{nombre}/{pestana}: {}", efecto.mensaje);
            }
        }
    }
}

#[test]
fn toda_accion_directa_funciona_con_datos() {
    let mut banco = Banco::nuevo("acciones");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    let mut errores = Vec::new();
    for (nombre, modulo) in todos() {
        for pestana in 0..modulo.pestanas().len() {
            let mut q = Consulta {
                pestana,
                ..Consulta::default()
            };
            let contenido = abrir(modulo, &mut cx, &mut q).unwrap();
            for accion in contenido.acciones {
                // Los borrados y el cierre del torneo tienen su propia prueba.
                let aparte = accion.clave.starts_with("eliminar") || accion.clave == "finalizar";
                if accion.pide != Pide::Nada || accion.red || aparte {
                    continue;
                }
                let filas = abrir(modulo, &mut cx, &mut q).unwrap().filas;
                let id = filas.first().map(|fila| fila.id).filter(|_| accion.fila);
                if accion.fila && id.is_none() {
                    continue;
                }
                if let Err(e) = modulo.ejecutar(&mut cx, &q, accion.clave, id, &Valores::default())
                {
                    errores.push(format!("{nombre}/{pestana} {}: {e}", accion.clave));
                }
            }
        }
    }
    assert!(errores.is_empty(), "{errores:#?}");
}

#[test]
fn un_torneo_llega_del_fixture_al_historial() {
    let mut banco = Banco::nuevo("torneo");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    let torneos = de(Module::Torneos);
    let mut q = Consulta::default();
    let id = Some(abrir(torneos, &mut cx, &mut q).unwrap().filas[0].id);
    let nada = Valores::default();
    for accion in ["asociar", "fixture"] {
        torneos.ejecutar(&mut cx, &q, accion, id, &nada).unwrap();
    }
    q.pestana = 1;
    let partidos = abrir(torneos, &mut cx, &mut q).unwrap().filas;
    assert!(!partidos.is_empty());
    for partido in partidos {
        let campos = torneos
            .formulario(&mut cx, &q, "editar", Some(partido.id))
            .unwrap();
        let valores = enviar(&campos, &[("local", "2"), ("visitante", "0")]);
        torneos
            .ejecutar(&mut cx, &q, "editar", Some(partido.id), &valores)
            .unwrap();
    }
    q.pestana = 0;
    torneos
        .ejecutar(&mut cx, &q, "finalizar", id, &nada)
        .unwrap();
    q.pestana = 3;
    let historial = abrir(torneos, &mut cx, &mut q).unwrap().filas;
    assert_eq!(historial.len(), 2);
}

#[test]
fn los_partidos_se_filtran_por_meses_y_minimos() {
    let mut banco = Banco::nuevo("filtros");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    let partidos = de(Module::Partidos);
    let mut cuantos = |filtros: &[(&'static str, &str)]| {
        let mut q = Consulta::default();
        for (clave, valor) in filtros {
            q.fijar(clave, (*valor).to_string());
        }
        abrir(partidos, &mut cx, &mut q).unwrap().filas.len()
    };
    // Uno es de marzo de 2026 sin goles; el otro, de hoy con dos goles y una asistencia.
    assert_eq!(cuantos(&[]), 2);
    assert_eq!(cuantos(&[("hasta", "2026-03")]), 1);
    assert_eq!(cuantos(&[("desde", "2026-03")]), 2);
    assert_eq!(cuantos(&[("goles", "2")]), 1);
    assert_eq!(cuantos(&[("goles", "3")]), 0);
    assert_eq!(cuantos(&[("asistencias", "1"), ("hasta", "2026-03")]), 0);
}

#[test]
fn se_eligen_los_equipos_de_un_torneo() {
    let mut banco = Banco::nuevo("equipos");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    let torneos = de(Module::Torneos);
    let mut q = Consulta::default();
    let id = Some(abrir(torneos, &mut cx, &mut q).unwrap().filas[0].id);
    let mut elegir = |valor: Option<&str>| {
        let campos = torneos.formulario(&mut cx, &q, "equipos", id).unwrap();
        if let Some(valor) = valor {
            let valores = enviar(&campos, &[("equipos", valor)]);
            torneos
                .ejecutar(&mut cx, &q, "equipos", id, &valores)
                .unwrap();
        }
        campos[0].valor.clone()
    };
    elegir(Some("1,2"));
    // Inscriptos en orden alfabético: Azules (2) y Rojos (1).
    assert_eq!(elegir(Some("2")), "2,1");
    assert_eq!(elegir(None), "2");
}

#[test]
fn se_crea_y_se_borra_una_notificacion() {
    let mut banco = Banco::nuevo("avisos");
    let mut cx = banco.ctx();
    let avisos = notificaciones();
    let mut q = Consulta::default();
    let campos = avisos.formulario(&mut cx, &q, "crear", None).unwrap();
    let vacio = enviar(&campos, &[]);
    assert!(avisos.ejecutar(&mut cx, &q, "crear", None, &vacio).is_err());
    let valores = enviar(
        &campos,
        &[("titulo", "Pagar la cancha"), ("tipo", "finanza")],
    );
    avisos
        .ejecutar(&mut cx, &q, "crear", None, &valores)
        .unwrap();
    let filas = abrir(avisos, &mut cx, &mut q).unwrap().filas;
    assert_eq!(filas.len(), 1);
    avisos
        .ejecutar(&mut cx, &q, "eliminar", Some(filas[0].id), &vacio)
        .unwrap();
    assert!(abrir(avisos, &mut cx, &mut q).unwrap().filas.is_empty());
}

#[test]
fn las_preferencias_se_guardan_y_se_restablecen() {
    let mut banco = Banco::nuevo("preferencias");
    let mut cx = banco.ctx();
    let reportes = de(Module::Estadisticas).pestanas().len() - 1;
    intentar(
        &mut cx,
        Module::Estadisticas,
        reportes,
        "reporte_auto",
        &[("dias", "7")],
    )
    .unwrap();
    intentar(
        &mut cx,
        Module::Ajustes,
        0,
        "copias_auto",
        &[("dias", "30")],
    )
    .unwrap();
    let guardados = cx.db.settings().unwrap();
    assert_eq!((guardados.reporte_dias, guardados.copias_dias), (7, 30));

    let (ajustes, q) = (de(Module::Ajustes), Consulta::default());
    let nada = Valores::default();
    for accion in ["aviso_version", "reparar", "restablecer"] {
        ajustes
            .ejecutar(&mut cx, &q, accion, None, &nada)
            .unwrap_or_else(|e| panic!("{accion}: {e}"));
        let buscar = cx.db.settings().unwrap().buscar_actualizaciones;
        assert_eq!(buscar, accion == "restablecer", "{accion}");
    }
    let fabrica = cx.db.settings().unwrap();
    assert_eq!((fabrica.reporte_dias, fabrica.copias_dias), (0, 7));
}

#[test]
fn cada_texto_fijo_tiene_ingles() {
    let mut banco = Banco::nuevo("ingles");
    let mut cx = banco.ctx();
    sembrar(&mut cx);
    let mut faltan = BTreeSet::new();
    let mut revisar = |texto: &str| {
        // Sin letras no hay nada que traducir.
        if texto.chars().any(char::is_alphabetic) && crate::textos::sin_ingles(texto) {
            faltan.insert(texto.to_string());
        }
    };
    recorrer(&mut cx, |_, _, modulo, contenido| {
        modulo.pestanas().iter().for_each(|p| revisar(p));
        for (indice, columna) in contenido.columnas.iter().enumerate() {
            revisar(columna.titulo);
            if columna.traducir {
                let celdas = contenido.filas.iter().map(|fila| &fila.celdas[indice]);
                celdas.for_each(|celda| revisar(&celda.texto));
            }
        }
        contenido
            .tarjetas
            .iter()
            .for_each(|(etiqueta, _)| revisar(etiqueta));
        contenido.filtros.iter().for_each(|f| revisar(f.etiqueta));
        for bloque in &contenido.bloques {
            if let Bloque::Dato(etiqueta, _) = bloque {
                revisar(etiqueta);
            }
        }
        for accion in &contenido.acciones {
            revisar(accion.etiqueta);
            accion.confirmar.into_iter().for_each(&mut revisar);
        }
    });
    for (_, modulo) in todos() {
        for pestana in 0..modulo.pestanas().len() {
            let mut q = Consulta {
                pestana,
                ..Consulta::default()
            };
            let contenido = abrir(modulo, &mut cx, &mut q).unwrap();
            let id = contenido.filas.first().map(|fila| fila.id);
            for accion in contenido
                .acciones
                .iter()
                .filter(|a| a.pide == Pide::Formulario)
            {
                for campo in modulo
                    .formulario(&mut cx, &q, accion.clave, id.filter(|_| accion.fila))
                    .unwrap_or_default()
                {
                    revisar(campo.etiqueta);
                    revisar(campo.seccion);
                }
            }
        }
    }
    assert!(
        faltan.is_empty(),
        "sin inglés ({}): {faltan:#?}",
        faltan.len()
    );
}
