//! Pequeños bloques reutilizables de la interfaz.

use gpui_kit::base::v_flex;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

/// Superficie principal de una pantalla.
pub fn screen(cx: &App) -> Div {
    let background = cx.theme().background;
    let foreground = cx.theme().foreground;
    v_flex().size_full().bg(background).text_color(foreground)
}

/// Tarjeta con borde y fondo suave.
pub fn card(cx: &App) -> Div {
    let background = cx.theme().secondary;
    let border = cx.theme().border;
    v_flex()
        .flex_1()
        .min_w(px(200.))
        .gap_2()
        .p_4()
        .rounded(px(10.))
        .border_1()
        .border_color(border)
        .bg(background)
}

/// Título de pantalla.
pub fn title(cx: &App, text: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(text.into())
}

/// Texto secundario.
pub fn muted(cx: &App, text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Texto de error.
pub fn error_text(cx: &App, text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().danger)
        .child(text.into())
}

/// Etiqueta pequeña en mayúsculas suaves.
pub fn caption(cx: &App, text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Valor destacado con su etiqueta.
pub fn stat(cx: &App, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    v_flex()
        .gap_0p5()
        .min_w(px(90.))
        .child(caption(cx, label))
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(value.into()),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::SharedString;

    #[test]
    fn shared_string_accepts_strings_and_static_str() {
        let owned: SharedString = String::from("hola").into();
        let borrowed: SharedString = "mundo".into();
        assert_eq!(owned.as_ref(), "hola");
        assert_eq!(borrowed.as_ref(), "mundo");
    }
}
