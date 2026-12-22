//! Abre la aplicación en una ventana sin pantalla y la usa con ratón y teclado.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, TestAppContext, Window, px, size,
};
use mifutbol_core::auth::ProfileStore;
use mifutbol_core::config::AppPaths;
use mifutbol_core::db::{Database, settings_repo};
use mifutbol_core::domain::{Language, Module};

use super::Vista;
use crate::app::{AppView, Screen};
use crate::modulos::{Ctx, Pide, sembrar};

const CLAVE: &str = "secreta1";

struct Sala {
    raiz: PathBuf,
    ventana: AnyWindowHandle,
    app: Entity<AppView>,
}

impl Drop for Sala {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.raiz).ok();
    }
}

impl Sala {
    /// Un perfil con contraseña; `con_datos` carga un registro de cada tipo.
    fn abrir(nombre: &str, con_datos: bool, cx: &mut TestAppContext) -> Self {
        let raiz =
            std::env::temp_dir().join(format!("mifutbol-ui-{nombre}-{}", std::process::id()));
        std::fs::remove_dir_all(&raiz).ok();
        let paths = AppPaths::with_root(&raiz);
        paths.ensure_dirs().unwrap();
        let cuentas = ProfileStore::open(&paths.users_file).unwrap();
        cuentas.create_profile("Ana", CLAVE).unwrap();
        if con_datos {
            let mut db = Database::open(&paths.db_usuario("Ana")).unwrap();
            sembrar(&mut Ctx {
                db: &mut db,
                paths: &paths,
                perfil: "Ana",
                cuentas: Some(&cuentas),
            });
            settings_repo::marcar_tutorial(db.conn()).unwrap();
        }
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::app::init(cx);
            super::init(cx);
        });
        let mut app = None;
        let ventana = cx.open_window(size(px(1220.), px(820.)), |window, cx| {
            let vista = cx.new(|cx| AppView::new(paths, window, cx));
            app = Some(vista.clone());
            Root::new(vista, window, cx)
        });
        let sala = Self {
            raiz,
            ventana: ventana.into(),
            app: app.unwrap(),
        };
        sala.dibujar(cx);
        sala
    }

    fn dibujar(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        cx.update_window(self.ventana, |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }

    /// Suelta la base antes de borrar la carpeta: Windows no borra archivos abiertos.
    fn cerrar(self, cx: &mut TestAppContext) {
        self.en_app(cx, |app, _, cx| {
            app.main = None;
            cx.notify();
        });
        self.dibujar(cx);
    }

    fn en_app<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut AppView, &mut Window, &mut Context<AppView>) -> R,
    ) -> R {
        let salida = cx
            .update_window(self.ventana, |_, window, cx| {
                self.app.update(cx, |app, cx| f(app, window, cx))
            })
            .unwrap();
        self.dibujar(cx);
        salida
    }

    fn en_vista<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Vista, &mut Window, &mut Context<Vista>) -> R,
    ) -> R {
        let vista = self.vista(cx).expect("la pantalla no tiene vista");
        let salida = cx
            .update_window(self.ventana, |_, window, cx| {
                vista.update(cx, |vista, cx| f(vista, window, cx))
            })
            .unwrap();
        self.dibujar(cx);
        salida
    }

    fn vista(&self, cx: &TestAppContext) -> Option<Entity<Vista>> {
        self.app
            .read_with(cx, |app, _| app.main.as_ref()?.vista.clone())
    }

    fn pantalla(&self, cx: &TestAppContext) -> Option<Screen> {
        self.app
            .read_with(cx, |app, _| app.main.as_ref().map(|main| main.screen))
    }

    fn teclas(&self, cx: &mut TestAppContext, teclas: &str) {
        cx.simulate_keystrokes(self.ventana, teclas);
        self.dibujar(cx);
    }

    fn escribir(&self, cx: &mut TestAppContext, texto: &str) {
        cx.simulate_input(self.ventana, texto);
        self.dibujar(cx);
    }

    fn pulsar(&self, cx: &mut TestAppContext, boton: &'static str) {
        cx.update_window(self.ventana, |_, window, cx| window.click(boton, cx))
            .unwrap();
        self.dibujar(cx);
    }

    fn entrar(&self, cx: &mut TestAppContext, clave: &str) {
        self.en_app(cx, |app, window, cx| {
            app.select_profile("Ana".into(), window, cx);
        });
        self.escribir(cx, clave);
        self.teclas(cx, "enter");
    }
}

#[gpui_kit::test]
fn cada_pantalla_se_dibuja_y_abre_sus_formularios(cx: &mut TestAppContext) {
    let sala = Sala::abrir("pantallas", true, cx);
    sala.entrar(cx, CLAVE);
    assert_eq!(sala.pantalla(cx), Some(Screen::Inicio));

    let mut pantallas = vec![Screen::Buscar, Screen::Notificaciones, Screen::Datos];
    pantallas.extend(
        Module::ALL
            .iter()
            .filter(|modulo| **modulo != Module::Ajustes)
            .map(|modulo| Screen::Modulo(*modulo)),
    );
    let mut sin_formulario = Vec::new();
    for idioma in [Language::Espanol, Language::English] {
        sala.en_app(cx, |app, window, cx| app.set_language(idioma, window, cx));
        for pantalla in &pantallas {
            sala.en_app(cx, |app, window, cx| app.navigate(*pantalla, window, cx));
            assert_eq!(sala.pantalla(cx), Some(*pantalla));
            let pestanas = sala.en_vista(cx, |vista, _, _| vista.modulo.pestanas().len());
            for pestana in 0..pestanas {
                let lugar = format!("{pantalla:?}/{pestana}");
                sala.en_vista(cx, |vista, window, cx| {
                    vista.cambiar_pestana(pestana, window, cx);
                });
                sala.en_vista(cx, |vista, _, cx| {
                    assert_eq!(vista.error, None, "{lugar}");
                    assert!(vista.carga.is_none(), "{lugar} sigue cargando");
                    if !vista.tabla.read(cx).delegate().filas.is_empty() {
                        vista
                            .tabla
                            .update(cx, |tabla, cx| tabla.set_selected_row(0, cx));
                    }
                });
                let formularios = sala.en_vista(cx, |vista, _, _| {
                    let acciones = vista.contenido.acciones.iter();
                    acciones
                        .filter(|a| a.pide == Pide::Formulario)
                        .filter(|a| !a.fila || vista.seleccion.is_some())
                        .copied()
                        .collect::<Vec<_>>()
                });
                for accion in formularios {
                    sala.en_vista(cx, |vista, window, cx| vista.pedir(accion, window, cx));
                    sala.en_vista(cx, |vista, window, cx| {
                        let lugar = format!("{lugar} {}", accion.clave);
                        if vista.formulario.is_none() {
                            sin_formulario.push(lugar);
                            return;
                        }
                        assert!(!vista.con_cambios(cx), "{lugar}: nace modificado");
                        vista.cancelar(window, cx);
                    });
                    sala.en_vista(cx, |vista, _, _| assert!(vista.formulario.is_none()));
                }
            }
        }
        sala.en_app(cx, |app, window, cx| {
            app.navigate(Screen::Modulo(Module::Ajustes), window, cx);
        });
    }
    // La única colección ya tiene todo el inventario: avisa en vez de abrir.
    assert_eq!(sin_formulario, ["Modulo(Colecciones)/2 agregar"; 2]);
    sala.cerrar(cx);
}

#[gpui_kit::test]
fn se_usa_de_punta_a_punta_con_el_teclado(cx: &mut TestAppContext) {
    let sala = Sala::abrir("teclado", false, cx);
    sala.entrar(cx, "otra");
    assert_eq!(sala.pantalla(cx), None);
    sala.app
        .read_with(cx, |app, _| assert!(app.login.error.is_some()));

    // El primer ingreso abre el tutorial.
    sala.entrar(cx, CLAVE);
    assert_eq!(sala.pantalla(cx), Some(Screen::Modulo(Module::Tutorial)));

    sala.teclas(cx, "ctrl-k");
    assert_eq!(sala.pantalla(cx), Some(Screen::Buscar));

    sala.en_app(cx, |app, window, cx| {
        app.navigate(Screen::Modulo(Module::Canchas), window, cx);
    });
    sala.teclas(cx, "ctrl-n");
    sala.escribir(cx, "Potrero");
    sala.en_vista(cx, |vista, _, cx| assert!(vista.con_cambios(cx)));

    // Salir con cambios pregunta antes; cancelar deja el formulario como estaba.
    sala.en_app(cx, |app, window, cx| {
        app.navigate(Screen::Inicio, window, cx);
    });
    assert_eq!(
        sala.pantalla(cx),
        Some(Screen::Modulo(Module::Canchas)),
        "salió sin preguntar"
    );
    sala.pulsar(cx, "cancel");
    sala.en_vista(cx, |vista, _, cx| assert!(vista.con_cambios(cx)));

    sala.teclas(cx, "ctrl-s");
    sala.en_vista(cx, |vista, _, cx| {
        assert!(vista.formulario.is_none());
        assert_eq!(vista.tabla.read(cx).delegate().filas.len(), 1);
    });

    // La búsqueda espera a que se deje de escribir.
    sala.teclas(cx, "ctrl-f");
    sala.escribir(cx, "zzz");
    cx.executor().advance_clock(Duration::from_millis(250));
    sala.dibujar(cx);
    sala.en_vista(cx, |vista, _, cx| {
        assert!(vista.tabla.read(cx).delegate().filas.is_empty());
    });

    // Aceptar la pregunta sí descarta el formulario y cierra la sesión.
    sala.teclas(cx, "ctrl-n");
    sala.escribir(cx, "Otra");
    sala.en_app(cx, |app, window, cx| app.logout(window, cx));
    assert!(sala.pantalla(cx).is_some(), "cerró sin preguntar");
    sala.pulsar(cx, "ok");
    assert_eq!(sala.pantalla(cx), None);

    // El tutorial ya se vio: desde el segundo ingreso abre Inicio.
    sala.entrar(cx, CLAVE);
    assert_eq!(sala.pantalla(cx), Some(Screen::Inicio));
    sala.cerrar(cx);
}
