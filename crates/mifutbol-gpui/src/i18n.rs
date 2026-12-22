//! Catálogo único de textos de la interfaz (español / inglés).

use mifutbol_core::domain::Language;

const STRINGS: &[(&str, &str, &str)] = &[
    ("app_title", "MiFutbolGPUI", "MiFutbolGPUI"),
    (
        "app_subtitle",
        "Tu carrera futbolística, en el escritorio.",
        "Your football career, on your desktop.",
    ),
    ("login_title", "Elige tu perfil", "Choose your profile"),
    (
        "login_subtitle",
        "Los perfiles se guardan en tu users.db local. La contraseña protege la entrada a la aplicación.",
        "Profiles live in your local users.db. The password guards entry to the app.",
    ),
    ("login_profiles", "Perfiles locales", "Local profiles"),
    (
        "login_empty",
        "Todavía no hay perfiles. Crea el primero para comenzar.",
        "There are no profiles yet. Create the first one to begin.",
    ),
    ("login_password", "Contraseña", "Password"),
    (
        "login_password_hint",
        "Déjala vacía si el perfil no tiene contraseña.",
        "Leave it empty if the profile has no password.",
    ),
    ("login_submit", "Iniciar sesión", "Sign in"),
    ("login_new", "Nuevo perfil", "New profile"),
    (
        "login_import",
        "Importar perfiles de MiFutbolC",
        "Import profiles from MiFutbolC",
    ),
    (
        "login_import_done",
        "Perfiles importados: {count}",
        "Imported profiles: {count}",
    ),
    (
        "login_import_row",
        "{name}: {rows} filas",
        "{name}: {rows} rows",
    ),
    ("login_create_title", "Crear perfil", "Create profile"),
    ("login_create_username", "Nombre de usuario", "Username"),
    (
        "login_create_password",
        "Contraseña (opcional)",
        "Password (optional)",
    ),
    ("login_create_submit", "Crear perfil", "Create profile"),
    ("login_create_cancel", "Cancelar", "Cancel"),
    (
        "login_enter_hint",
        "Consejo: pulsa Enter para iniciar sesión.",
        "Tip: press Enter to sign in.",
    ),
    (
        "login_no_profile",
        "Selecciona un perfil o crea uno nuevo.",
        "Select a profile or create a new one.",
    ),
    (
        "login_error_prefix",
        "No se pudo iniciar sesión: ",
        "Could not sign in: ",
    ),
    (
        "create_error_prefix",
        "No se pudo crear el perfil: ",
        "Could not create the profile: ",
    ),
    (
        "err_username_required",
        "el nombre de usuario es obligatorio",
        "username is required",
    ),
    (
        "err_username_too_long",
        "el nombre de usuario es demasiado largo (máximo 64 caracteres)",
        "username is too long (maximum 64 characters)",
    ),
    (
        "err_username_invalid",
        "el nombre contiene caracteres no válidos",
        "the name contains invalid characters",
    ),
    (
        "err_user_exists",
        "ya existe un perfil con ese nombre",
        "a profile with that name already exists",
    ),
    (
        "err_invalid_credentials",
        "usuario o contraseña incorrectos",
        "wrong username or password",
    ),
    (
        "err_profile_db",
        "no se pudo acceder a la base de datos de perfiles",
        "could not access the profiles database",
    ),
    (
        "err_profile_io",
        "no se pudo preparar el directorio de perfiles",
        "could not prepare the profiles directory",
    ),
    (
        "err_open_db",
        "no se pudo abrir la base de datos del perfil: ",
        "could not open the profile database: ",
    ),
    ("sidebar_home", "Inicio", "Home"),
    ("sidebar_search", "Buscar (Ctrl+K)", "Search (Ctrl+K)"),
    ("sidebar_notifications", "Notificaciones", "Notifications"),
    ("sidebar_profile", "Perfil", "Profile"),
    ("sidebar_logout", "Cerrar sesión", "Sign out"),
    ("sidebar_mode", "Modo", "Mode"),
    ("mode_simple", "Simple", "Simple"),
    ("mode_advanced", "Avanzado", "Advanced"),
    ("mode_custom", "Personalizado", "Custom"),
    ("language_es", "Español", "Spanish"),
    ("language_en", "Inglés", "English"),
    ("theme_light", "Claro", "Light"),
    ("theme_dark", "Oscuro", "Dark"),
    ("theme_blue", "Azul", "Blue"),
    ("theme_green", "Verde", "Green"),
    ("theme_red", "Rojo", "Red"),
    ("theme_purple", "Morado", "Purple"),
    ("theme_classic", "Clásico", "Classic"),
    ("theme_high_contrast", "Alto contraste", "High contrast"),
    ("home_greeting", "¡Hola, {name}!", "Hello, {name}!"),
    (
        "home_subtitle",
        "Este es el resumen de tu actividad.",
        "Here is a summary of your activity.",
    ),
    ("home_refresh", "Actualizar", "Refresh"),
    ("home_month", "Mes en curso", "Current month"),
    ("home_matches", "Partidos", "Matches"),
    ("home_goals", "Goles", "Goals"),
    ("home_assists", "Asistencias", "Assists"),
    ("home_record", "V / E / D", "W / D / L"),
    ("home_performance", "Rendimiento", "Performance"),
    ("home_streak", "Racha", "Streak"),
    ("home_streak_positive", "Racha positiva", "Winning streak"),
    ("home_streak_negative", "Racha negativa", "Losing streak"),
    ("home_streak_neutral", "Sin racha", "No streak"),
    ("home_streak_count", "{count} partidos", "{count} matches"),
    ("home_next_match", "Próximo partido", "Next match"),
    ("home_last_match", "Último partido", "Last match"),
    (
        "home_no_matches",
        "Sin partidos registrados",
        "No matches recorded",
    ),
    (
        "home_match_line",
        "{goles} goles · {asistencias} asistencias · {resultado}",
        "{goles} goals · {asistencias} assists · {resultado}",
    ),
    ("home_injuries", "Lesiones activas", "Active injuries"),
    ("home_budget", "Presupuesto", "Budget"),
    (
        "home_budget_ok",
        "Sin alertas de presupuesto",
        "No budget alerts",
    ),
    ("home_achievement", "Logro cercano", "Closest achievement"),
    (
        "home_no_achievement",
        "Sin logros cercanos",
        "No close achievements",
    ),
    ("home_schema", "Esquema", "Schema"),
    ("home_database", "Base de datos", "Database"),
    ("home_version", "Versión {version}", "Version {version}"),
    (
        "home_unavailable",
        "No se pudo cargar el resumen: ",
        "Could not load the summary: ",
    ),
    ("result_win", "Victoria", "Win"),
    ("result_draw", "Empate", "Draw"),
    ("result_loss", "Derrota", "Loss"),
    ("result_na", "No aplica", "N/A"),
    ("settings_general", "General", "General"),
    ("settings_data", "Datos", "Data"),
    ("settings_text_size", "Tamaño de texto", "Text size"),
    ("text_size_small", "Compacto", "Compact"),
    ("text_size_medium", "Normal", "Normal"),
    ("text_size_large", "Grande", "Large"),
    ("settings_title", "Ajustes", "Settings"),
    (
        "settings_subtitle",
        "Tema, idioma y modo del menú. Los cambios se guardan en tu perfil al instante.",
        "Theme, language and menu mode. Changes are saved to your profile right away.",
    ),
    ("settings_appearance", "Apariencia", "Appearance"),
    ("settings_theme", "Tema", "Theme"),
    ("settings_accent", "Color de acento", "Accent colour"),
    ("accent_theme", "Del tema", "From the theme"),
    ("accent_yellow", "Amarillo", "Yellow"),
    ("settings_language", "Idioma", "Language"),
    ("settings_navigation", "Navegación", "Navigation"),
    ("settings_mode", "Modo de menú", "Menu mode"),
    (
        "settings_mode_simple_desc",
        "Solo los módulos esenciales para el día a día.",
        "Only the essential modules for everyday use.",
    ),
    (
        "settings_mode_advanced_desc",
        "Todos los módulos disponibles.",
        "All available modules.",
    ),
    (
        "settings_mode_custom_desc",
        "Elige qué módulos ocultar en Datos › Módulos visibles.",
        "Choose which modules to hide in Data › Visible modules.",
    ),
    ("settings_account", "Cuenta", "Account"),
    ("settings_profile", "Perfil actual", "Current profile"),
    ("settings_db_file", "Archivo de datos", "Data file"),
    (
        "settings_saved",
        "Guardado automático activo.",
        "Autosave enabled.",
    ),
    (
        "settings_save_error",
        "No se pudo guardar la configuración: ",
        "Could not save settings: ",
    ),
];

/// Devuelve el texto traducido de `key`. Si falta, devuelve la propia clave (visible en pruebas).
#[must_use]
pub fn tr(language: Language, key: &'static str) -> &'static str {
    let index = if matches!(language, Language::English) {
        2
    } else {
        1
    };
    STRINGS
        .iter()
        .find(|(candidate, _, _)| *candidate == key)
        .map_or(key, |row| if index == 2 { row.2 } else { row.1 })
}

/// Formatea un texto del catálogo sustituyendo `{clave}` por su valor.
#[must_use]
pub fn tr_fmt(language: Language, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut text = tr(language, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// Etiqueta traducida de un tema de MiFutbol.
#[must_use]
pub fn theme_label(language: Language, theme: mifutbol_core::domain::Theme) -> &'static str {
    use mifutbol_core::domain::Theme;
    match theme {
        Theme::Light => tr(language, "theme_light"),
        Theme::Dark => tr(language, "theme_dark"),
        Theme::Blue => tr(language, "theme_blue"),
        Theme::Green => tr(language, "theme_green"),
        Theme::Red => tr(language, "theme_red"),
        Theme::Purple => tr(language, "theme_purple"),
        Theme::Classic => tr(language, "theme_classic"),
        Theme::HighContrast => tr(language, "theme_high_contrast"),
    }
}

/// Etiqueta traducida de un tamaño de texto.
#[must_use]
pub fn text_size_label(language: Language, size: mifutbol_core::domain::TextSize) -> &'static str {
    use mifutbol_core::domain::TextSize;
    match size {
        TextSize::Small => tr(language, "text_size_small"),
        TextSize::Medium => tr(language, "text_size_medium"),
        TextSize::Large => tr(language, "text_size_large"),
    }
}

/// Etiqueta traducida de un idioma.
#[must_use]
pub fn language_label(language: Language, value: Language) -> &'static str {
    match value {
        Language::Espanol => tr(language, "language_es"),
        Language::English => tr(language, "language_en"),
    }
}

/// Etiqueta traducida de un modo de menú.
#[must_use]
pub fn mode_label(language: Language, mode: mifutbol_core::domain::Mode) -> &'static str {
    use mifutbol_core::domain::Mode;
    match mode {
        Mode::Simple => tr(language, "mode_simple"),
        Mode::Advanced => tr(language, "mode_advanced"),
        Mode::Custom => tr(language, "mode_custom"),
    }
}

/// Código de locale para gpui-component.
#[must_use]
pub const fn locale_code(language: Language) -> &'static str {
    match language {
        Language::Espanol => "es",
        Language::English => "en",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keys_are_unique_and_translations_non_empty() {
        let mut keys: Vec<_> = STRINGS.iter().map(|row| row.0).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(
            keys.len(),
            STRINGS.len(),
            "hay claves duplicadas en el catálogo"
        );
        for (key, es, en) in STRINGS {
            assert!(!key.is_empty());
            assert!(!es.is_empty(), "falta español para {key}");
            assert!(!en.is_empty(), "falta inglés para {key}");
        }
    }

    #[test]
    fn translates_and_formats() {
        assert_eq!(tr(Language::Espanol, "login_submit"), "Iniciar sesión");
        assert_eq!(tr(Language::English, "login_submit"), "Sign in");
        assert_eq!(
            tr_fmt(Language::Espanol, "home_greeting", &[("name", "Hamer")]),
            "¡Hola, Hamer!"
        );
        assert_eq!(
            tr_fmt(Language::English, "home_greeting", &[("name", "Hamer")]),
            "Hello, Hamer!"
        );
        assert_eq!(
            tr(Language::English, "clave_inexistente"),
            "clave_inexistente"
        );
    }
}
