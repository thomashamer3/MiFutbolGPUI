//! Pantallas de la aplicación.

pub mod home;
pub mod login;
pub mod settings;

use gpui_kit::base::v_flex;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::Module;

use crate::app::{AppView, Screen};
use crate::i18n::tr;

/// Dibuja la pantalla activa de la sesión.
pub fn render(app: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let Some(main) = app.main.as_ref() else {
        return div().into_any_element();
    };
    let screen = main.screen;
    let lang = main.settings.language;
    let contenido = match main.vista.clone() {
        // La vista ocupa el alto disponible: su tabla se desplaza por dentro.
        Some(vista) => div().size_full().child(vista).into_any_element(),
        None => {
            let pagina = if screen == Screen::Inicio {
                home::render(app, window, cx)
            } else {
                settings::render(app, window, cx)
            };
            div()
                .id("main-content")
                .size_full()
                .overflow_y_scroll()
                .child(pagina)
                .into_any_element()
        }
    };
    let es_datos = screen == Screen::Datos;
    let pestanas = (es_datos || screen == Screen::Modulo(Module::Ajustes)).then(|| {
        div().px_6().pt_4().child(
            TabBar::new("ajustes")
                .segmented()
                .selected_index(usize::from(es_datos))
                .child(Tab::new().label(tr(lang, "settings_general")))
                .child(Tab::new().label(tr(lang, "settings_data")))
                .on_click(cx.listener(|app, indice: &usize, window, cx| {
                    let destino = if *indice == 0 {
                        Screen::Modulo(Module::Ajustes)
                    } else {
                        Screen::Datos
                    };
                    app.navigate(destino, window, cx);
                })),
        )
    });
    v_flex()
        .flex_1()
        .h_full()
        .min_w_0()
        .children(pestanas)
        .child(div().flex_1().w_full().min_h_0().child(contenido))
        .into_any_element()
}
