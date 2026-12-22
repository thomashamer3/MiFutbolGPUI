//! Barra lateral de navegación.

use gpui_kit::base::v_flex;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Side;
use gpui_kit::component::button::Button;
use gpui_kit::component::sidebar::{Sidebar, SidebarMenu, SidebarMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::{Mode, Module};

use crate::app::{AppView, Screen};
use crate::i18n::{mode_label, tr};

/// Módulos visibles para el modo activo, respetando los menús ocultos.
#[must_use]
pub fn visible_modules(mode: Mode, hidden: &[String]) -> Vec<Module> {
    Module::ALL
        .iter()
        .copied()
        .filter(|module| module.is_visible(mode, hidden))
        .collect()
}

pub fn render(app: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let Some(main) = app.main.as_ref() else {
        return div().into_any_element();
    };
    let lang = main.settings.language;
    let mode = main.settings.mode;
    let hidden = main.hidden_menus.clone();
    let screen = main.screen;
    let unread = main.unread;
    let username = main.username.clone();
    let modules = visible_modules(mode, &hidden);
    let foreground = cx.theme().sidebar_foreground;
    let muted = cx.theme().muted_foreground;

    let item = |id: String, label: SharedString, destino: Screen, activo: bool| {
        SidebarMenuItem::new(label)
            .id(id)
            .active(activo)
            .on_click(cx.listener(
                move |this: &mut AppView,
                      _: &ClickEvent,
                      window: &mut Window,
                      cx: &mut Context<AppView>| {
                    this.navigate(destino, window, cx);
                },
            ))
    };
    let avisos = if unread > 0 {
        format!("{} ({unread})", tr(lang, "sidebar_notifications"))
    } else {
        tr(lang, "sidebar_notifications").to_string()
    };
    let mut items: Vec<SidebarMenuItem> = [
        (
            "nav-inicio",
            tr(lang, "sidebar_home").into(),
            Screen::Inicio,
        ),
        (
            "nav-buscar",
            tr(lang, "sidebar_search").into(),
            Screen::Buscar,
        ),
        ("nav-avisos", avisos.into(), Screen::Notificaciones),
    ]
    .into_iter()
    .map(|(id, label, destino)| item(id.to_string(), label, destino, screen == destino))
    .collect();
    items.extend(modules.into_iter().map(|module| {
        let destino = Screen::Modulo(module);
        let activo = screen == destino || (module == Module::Ajustes && screen == Screen::Datos);
        item(
            format!("nav-{}", module.key()),
            module.etiqueta(lang).into(),
            destino,
            activo,
        )
    }));
    let menu = SidebarMenu::new().children(items);

    let header = v_flex()
        .px_3()
        .py_3()
        .gap_0p5()
        .text_color(foreground)
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(tr(lang, "app_title")),
        )
        .child(
            div()
                .text_xs()
                .text_color(muted)
                .child(format!("{}: {username}", tr(lang, "sidebar_profile"))),
        );

    let footer = v_flex()
        .px_3()
        .py_3()
        .gap_2()
        .text_color(foreground)
        .child(
            div()
                .text_xs()
                .text_color(muted)
                .child(SharedString::from(format!(
                    "{}: {}",
                    tr(lang, "sidebar_mode"),
                    mode_label(lang, mode)
                ))),
        )
        .child(
            Button::new("sidebar-logout")
                .label(tr(lang, "sidebar_logout"))
                .outline()
                .w_full()
                .on_click(cx.listener(
                    |this: &mut AppView,
                     _: &ClickEvent,
                     window: &mut Window,
                     cx: &mut Context<AppView>| {
                        this.logout(window, cx);
                    },
                )),
        );

    let sidebar: Sidebar<SidebarMenu> = Sidebar::new("main-sidebar")
        .side(Side::Left)
        .collapsible(false)
        .collapsed(false)
        .header(header)
        .footer(footer)
        .child(menu);
    sidebar.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::visible_modules;
    use mifutbol_core::domain::{Mode, Module};

    #[test]
    fn simple_mode_hides_advanced_modules() {
        let visible = visible_modules(Mode::Simple, &[]);
        assert!(visible.contains(&Module::Partidos));
        assert!(visible.contains(&Module::Ajustes));
        assert!(!visible.contains(&Module::Torneos));
    }

    #[test]
    fn advanced_mode_shows_all_modules() {
        assert_eq!(
            visible_modules(Mode::Advanced, &[]).len(),
            Module::ALL.len()
        );
    }

    #[test]
    fn custom_mode_respects_hidden_and_pins() {
        let hidden = vec![
            "torneos".to_string(),
            "settings".to_string(),
            "sincronizacion".to_string(),
        ];
        let visible = visible_modules(Mode::Custom, &hidden);
        assert!(!visible.contains(&Module::Torneos));
        assert!(visible.contains(&Module::Partidos));
        assert!(visible.contains(&Module::Ajustes));
        assert!(visible.contains(&Module::Sincronizacion));
    }
}
