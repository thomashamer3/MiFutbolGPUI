//! Aplicación de los temas de MiFutbol sobre el tema de gpui-component.

use gpui_kit::component::theme::{Theme as ComponentTheme, ThemeMode};
use gpui_kit::{Anchor, App, Window, hsla, px};
use mifutbol_core::domain::{AppSettings, TextSize, Theme as AppTheme};

/// Modo base (claro u oscuro) para cada tema de MiFutbol.
#[must_use]
pub const fn base_mode(theme: AppTheme) -> ThemeMode {
    match theme {
        AppTheme::Dark => ThemeMode::Dark,
        AppTheme::Light
        | AppTheme::Blue
        | AppTheme::Green
        | AppTheme::Red
        | AppTheme::Purple
        | AppTheme::Classic
        | AppTheme::HighContrast => ThemeMode::Light,
    }
}

/// Aplica el tema y el tamaño de texto elegidos en Ajustes a toda la aplicación.
pub fn apply_theme(settings: &AppSettings, window: Option<&mut Window>, cx: &mut App) {
    let theme = settings.theme;
    let mode = base_mode(theme);
    ComponentTheme::change(mode, window, cx);
    ComponentTheme::update(cx, |component| {
        component.font_size = match settings.text_size {
            TextSize::Small => px(14.),
            TextSize::Medium => px(16.),
            TextSize::Large => px(19.),
        };
        // Arriba taparía los botones de cada pantalla.
        component.notification.placement = Anchor::BottomRight;
        // El gris oscuro de fábrica no llega al contraste mínimo de lectura (4,5:1).
        component.table_head_foreground = component.muted_foreground;
    });
    ComponentTheme::update(cx, |component| {
        let (negro, blanco) = (hsla(0.0, 0.0, 0.0, 1.0), hsla(0.0, 0.0, 1.0, 1.0));
        // El acento elegido manda sobre el color del tema, salvo en alto contraste.
        let (accent, foreground) = match (theme, settings.acento) {
            (AppTheme::HighContrast, _) => (negro, blanco),
            (_, 1) | (AppTheme::Blue, _) if settings.acento <= 1 => (component.blue, blanco),
            (_, 2) => (component.magenta, blanco),
            (_, 3) => (component.green, negro),
            (_, 4) => (component.yellow, negro),
            (AppTheme::Green, _) => (component.green, negro),
            (AppTheme::Red, _) => (component.red, blanco),
            (AppTheme::Purple, _) => (component.magenta, blanco),
            _ => return,
        };
        component.accent = accent;
        component.accent_foreground = foreground;
        component.primary = accent;
        component.primary_foreground = foreground;
        component.primary_hover = accent;
        component.primary_active = accent;
        component.button_primary = accent;
        component.button_primary_foreground = foreground;
        component.button_primary_hover = accent;
        component.button_primary_active = accent;
        component.sidebar_primary = accent;
        component.sidebar_primary_foreground = foreground;
        if matches!(theme, AppTheme::HighContrast) {
            component.border = hsla(0.0, 0.0, 0.0, 1.0);
            component.ring = hsla(0.0, 0.0, 0.0, 1.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dark_theme_uses_dark_mode() {
        assert!(matches!(base_mode(AppTheme::Dark), ThemeMode::Dark));
        assert!(matches!(base_mode(AppTheme::Light), ThemeMode::Light));
        assert!(matches!(
            base_mode(AppTheme::HighContrast),
            ThemeMode::Light
        ));
    }
}
