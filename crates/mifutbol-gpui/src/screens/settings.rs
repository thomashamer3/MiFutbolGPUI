//! Pantalla de Ajustes: tema, idioma, modo de menú y cuenta.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::{Language, Mode, TextSize, Theme};

use crate::app::AppView;
use crate::i18n::{language_label, mode_label, text_size_label, theme_label, tr, tr_fmt};
use crate::widgets;

/// Nombre de cada color de acento; la posición es el código que se guarda.
const ACENTOS: [&str; 5] = [
    "accent_theme",
    "theme_blue",
    "theme_purple",
    "theme_green",
    "accent_yellow",
];

fn field_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn mode_description(lang: Language, mode: Mode) -> &'static str {
    match mode {
        Mode::Simple => tr(lang, "settings_mode_simple_desc"),
        Mode::Advanced => tr(lang, "settings_mode_advanced_desc"),
        Mode::Custom => tr(lang, "settings_mode_custom_desc"),
    }
}

pub fn render(app: &mut AppView, _window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let Some(main) = app.main.as_ref() else {
        return div().into_any_element();
    };
    let lang = main.settings.language;
    let current_theme = main.settings.theme;
    let current_accent = main.settings.acento;
    let current_language = main.settings.language;
    let current_mode = main.settings.mode;
    let current_size = main.settings.text_size;
    let username = main.username.clone();
    let db_path = main.sesion.db_path.display().to_string();
    let db_version = main.db_version;
    let settings_error = main.settings_error.clone();

    let mut theme_buttons: Vec<Button> = Vec::new();
    for &theme in Theme::ALL {
        let button = Button::new(format!("theme-{}", theme as i32)).label(theme_label(lang, theme));
        let button = if theme == current_theme {
            button.primary()
        } else {
            button.outline()
        };
        theme_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.set_theme(theme, window, cx);
            },
        )));
    }

    let mut accent_buttons: Vec<Button> = Vec::new();
    for (acento, clave) in (0..).zip(ACENTOS) {
        let button = Button::new(format!("accent-{acento}")).label(tr(lang, clave));
        let button = if acento == current_accent {
            button.primary()
        } else {
            button.outline()
        };
        accent_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.set_accent(acento, window, cx);
            },
        )));
    }

    let mut size_buttons: Vec<Button> = Vec::new();
    for &size in TextSize::ALL {
        let button =
            Button::new(format!("text-size-{}", size as i32)).label(text_size_label(lang, size));
        let button = if size == current_size {
            button.primary()
        } else {
            button.outline()
        };
        size_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.set_text_size(size, window, cx);
            },
        )));
    }

    let mut language_buttons: Vec<Button> = Vec::new();
    for &language in Language::ALL {
        let button = Button::new(format!("language-{}", language as i32))
            .label(language_label(lang, language));
        let button = if language == current_language {
            button.primary()
        } else {
            button.outline()
        };
        language_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.set_language(language, window, cx);
            },
        )));
    }

    let mut mode_buttons: Vec<Button> = Vec::new();
    for &mode in Mode::ALL {
        let button = Button::new(format!("mode-{}", mode as i32)).label(mode_label(lang, mode));
        let button = if mode == current_mode {
            button.primary()
        } else {
            button.outline()
        };
        mode_buttons.push(button.on_click(cx.listener(
            move |this: &mut AppView,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<AppView>| {
                this.set_mode(mode, window, cx);
            },
        )));
    }

    let appearance_card = widgets::card(cx)
        .child(widgets::title(cx, tr(lang, "settings_appearance")))
        .child(field_label(tr(lang, "settings_theme")))
        .child(h_flex().flex_wrap().gap_2().children(theme_buttons))
        .child(field_label(tr(lang, "settings_accent")))
        .child(h_flex().flex_wrap().gap_2().children(accent_buttons))
        .child(field_label(tr(lang, "settings_text_size")))
        .child(h_flex().flex_wrap().gap_2().children(size_buttons))
        .child(field_label(tr(lang, "settings_language")))
        .child(h_flex().flex_wrap().gap_2().children(language_buttons));

    let navigation_card = widgets::card(cx)
        .child(widgets::title(cx, tr(lang, "settings_navigation")))
        .child(field_label(tr(lang, "settings_mode")))
        .child(h_flex().flex_wrap().gap_2().children(mode_buttons))
        .child(widgets::muted(cx, mode_description(lang, current_mode)));

    let version_text = tr_fmt(
        lang,
        "home_version",
        &[("version", &db_version.to_string())],
    );
    let account_status = match settings_error {
        Some(error) => widgets::error_text(cx, error),
        None => div()
            .text_sm()
            .text_color(cx.theme().success)
            .child(tr(lang, "settings_saved")),
    };
    let account_card = widgets::card(cx)
        .child(widgets::title(cx, tr(lang, "settings_account")))
        .child(widgets::muted(
            cx,
            SharedString::from(format!("{}: {username}", tr(lang, "settings_profile"))),
        ))
        .child(widgets::muted(
            cx,
            SharedString::from(format!("{}: {}", tr(lang, "settings_db_file"), db_path)),
        ))
        .child(widgets::caption(
            cx,
            SharedString::from(format!("{}: {version_text}", tr(lang, "home_schema"))),
        ))
        .child(account_status);

    v_flex()
        .size_full()
        .p_8()
        .gap_5()
        .child(widgets::title(cx, tr(lang, "settings_title")))
        .child(widgets::muted(cx, tr(lang, "settings_subtitle")))
        .child(appearance_card)
        .child(navigation_card)
        .child(account_card)
        .into_any_element()
}
