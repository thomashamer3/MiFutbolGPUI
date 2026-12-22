//! Pantalla de inicio de sesión y creación de perfiles.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Disableable as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::Language;

use crate::app::AppView;
use crate::i18n::{language_label, tr};
use crate::widgets;

pub fn render(app: &mut AppView, _window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let background = cx.theme().background;
    let border = cx.theme().border;
    let secondary = cx.theme().secondary;

    let lang = app.login.language;
    let profiles = app.login.profiles.clone();
    let selected = app.login.selected.clone();
    let show_create = app.login.show_create;
    let busy = app.login.busy.is_some();
    let mut profile_buttons = Vec::with_capacity(profiles.len());
    for name in &profiles {
        let is_selected = selected.as_deref() == Some(name.as_str());
        let button = Button::new(format!("profile-{name}"))
            .label(name.clone())
            .w_full();
        let button = if is_selected {
            button.primary()
        } else {
            button.outline()
        };
        let name_for_click = name.clone();
        profile_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.select_profile(name_for_click.clone(), window, cx);
            },
        )));
    }
    let profiles_section = if profiles.is_empty() {
        v_flex().child(widgets::muted(cx, tr(lang, "login_empty")))
    } else {
        v_flex()
            .gap_1()
            .child(widgets::caption(cx, tr(lang, "login_profiles")))
            .children(profile_buttons)
    };

    let password_entity = app.login.password.clone();
    let login_controls: AnyElement = if profiles.is_empty() {
        div().into_any_element()
    } else {
        let submit = Button::new("login-submit")
            .label(tr(lang, "login_submit"))
            .primary()
            .loading(busy)
            .disabled(busy)
            .w_full()
            .on_click(cx.listener(
                |this: &mut AppView,
                 _: &ClickEvent,
                 window: &mut Window,
                 cx: &mut Context<AppView>| {
                    this.try_login(window, cx);
                },
            ));
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(lang, "login_password")),
            )
            .child(Input::new(&password_entity).id("login-password").w_full())
            .child(widgets::caption(cx, tr(lang, "login_password_hint")))
            .child(submit)
            .into_any_element()
    };

    let language_buttons: Vec<Button> = Language::ALL
        .iter()
        .map(|&language| {
            let button = Button::new(format!("login-language-{}", language as i32))
                .label(language_label(language, language));
            let button = if language == lang {
                button.primary()
            } else {
                button.outline()
            };
            button.on_click(cx.listener(
                move |this: &mut AppView,
                      _: &ClickEvent,
                      _window: &mut Window,
                      cx: &mut Context<AppView>| {
                    this.set_login_language(language, cx);
                },
            ))
        })
        .collect();

    let import_section = app.login.importables.then(|| {
        Button::new("login-import")
            .label(tr(lang, "login_import"))
            .outline()
            .loading(busy)
            .disabled(busy)
            .w_full()
            .on_click(cx.listener(
                |this: &mut AppView,
                 _: &ClickEvent,
                 window: &mut Window,
                 cx: &mut Context<AppView>| {
                    this.import_profiles(window, cx);
                },
            ))
    });
    let notice: Vec<Div> = app
        .login
        .notice
        .iter()
        .map(|linea| widgets::muted(cx, linea.clone()))
        .collect();

    let error_message = app
        .login
        .error
        .clone()
        .or_else(|| app.startup_error.clone());
    let error_section = match error_message {
        Some(message) => widgets::error_text(cx, message),
        None => div(),
    };

    let create_section: AnyElement = if show_create {
        let username_entity = app.login.create_username.clone();
        let create_password_entity = app.login.create_password.clone();
        let submit = Button::new("create-submit")
            .label(tr(lang, "login_create_submit"))
            .primary()
            .loading(busy)
            .disabled(busy)
            .on_click(cx.listener(
                |this: &mut AppView,
                 _: &ClickEvent,
                 window: &mut Window,
                 cx: &mut Context<AppView>| {
                    this.submit_create_profile(window, cx);
                },
            ));
        let cancel = Button::new("create-cancel")
            .label(tr(lang, "login_create_cancel"))
            .outline()
            .on_click(cx.listener(
                |this: &mut AppView,
                 _: &ClickEvent,
                 _window: &mut Window,
                 cx: &mut Context<AppView>| {
                    this.close_create_form(cx);
                },
            ));
        v_flex()
            .gap_2()
            .p_4()
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(background)
            .child(widgets::title(cx, tr(lang, "login_create_title")))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(lang, "login_create_username")),
            )
            .child(Input::new(&username_entity).id("create-username").w_full())
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(lang, "login_create_password")),
            )
            .child(
                Input::new(&create_password_entity)
                    .id("create-password")
                    .w_full(),
            )
            .child(h_flex().gap_2().child(submit).child(cancel))
            .into_any_element()
    } else {
        Button::new("login-new-profile")
            .label(tr(lang, "login_new"))
            .outline()
            .w_full()
            .on_click(cx.listener(
                |this: &mut AppView,
                 _: &ClickEvent,
                 window: &mut Window,
                 cx: &mut Context<AppView>| {
                    this.open_create_form(window, cx);
                },
            ))
            .into_any_element()
    };

    let card = v_flex()
        .w_full()
        .flex_shrink_0()
        .max_w(px(480.))
        .gap_3()
        .p_8()
        .rounded(px(14.))
        .border_1()
        .border_color(border)
        .bg(secondary)
        .child(
            h_flex()
                .justify_between()
                .child(widgets::title(cx, tr(lang, "app_title")))
                .child(h_flex().gap_1().children(language_buttons)),
        )
        .child(widgets::muted(cx, tr(lang, "app_subtitle")))
        .child(div().w_full().h(px(1.)).bg(border))
        .child(widgets::title(cx, tr(lang, "login_title")))
        .child(widgets::muted(cx, tr(lang, "login_subtitle")))
        .child(profiles_section)
        .child(login_controls)
        .child(error_section)
        .child(create_section)
        .children(import_section)
        .children(notice)
        .child(widgets::caption(cx, tr(lang, "login_enter_hint")));

    // Con avisos, muchos perfiles o una ventana baja, la tarjeta no cabe entera.
    widgets::screen(cx)
        .id("login")
        .overflow_y_scroll()
        .child(
            v_flex()
                .w_full()
                .min_h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .p_6()
                .child(card),
        )
        .into_any_element()
}
