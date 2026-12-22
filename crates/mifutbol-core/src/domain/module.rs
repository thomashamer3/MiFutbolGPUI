//! Catálogo de módulos de la aplicación (compartido por GPUI y servicios).

use crate::domain::models::{Language, Mode};

/// Módulos funcionales de MiFutbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Module {
    #[default]
    Calendario,
    Camisetas,
    Canchas,
    Botines,
    Equipos,
    Partidos,
    Lesiones,
    Estadisticas,
    Logros,
    Financiamiento,
    Torneos,
    Temporadas,
    Analisis,
    Bienestar,
    Carrera,
    Recordatorios,
    Colecciones,
    Records,
    Tiendas,
    Media,
    Tutorial,
    Resumen,
    Amigos,
    Ajustes,
    Sincronizacion,
    Progresion,
    EntrenadorIa,
    Usuario,
}

impl Module {
    /// Todos los módulos en el orden canónico del menú.
    pub const ALL: [Self; 28] = [
        Self::Calendario,
        Self::Camisetas,
        Self::Canchas,
        Self::Botines,
        Self::Equipos,
        Self::Partidos,
        Self::Lesiones,
        Self::Estadisticas,
        Self::Logros,
        Self::Financiamiento,
        Self::Torneos,
        Self::Temporadas,
        Self::Analisis,
        Self::Bienestar,
        Self::Carrera,
        Self::Recordatorios,
        Self::Colecciones,
        Self::Records,
        Self::Tiendas,
        Self::Media,
        Self::Tutorial,
        Self::Resumen,
        Self::Amigos,
        Self::Ajustes,
        Self::Sincronizacion,
        Self::Progresion,
        Self::EntrenadorIa,
        Self::Usuario,
    ];

    /// Clave de `custom_menus` (nombres de `menu_custom_menus` de MiFutbolC).
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Calendario => "calendario",
            Self::Camisetas => "camisetas",
            Self::Canchas => "canchas",
            Self::Botines => "botines",
            Self::Equipos => "equipos",
            Self::Partidos => "partidos",
            Self::Lesiones => "lesiones",
            Self::Estadisticas => "estadisticas",
            Self::Logros => "logros",
            Self::Financiamiento => "financiamiento",
            Self::Torneos => "torneos",
            Self::Temporadas => "temporada",
            Self::Analisis => "analisis",
            Self::Bienestar => "bienestar",
            Self::Carrera => "carrera",
            Self::Recordatorios => "recordatorios",
            Self::Colecciones => "colecciones",
            Self::Records => "records_rankings",
            Self::Tiendas => "tiendas",
            Self::Media => "media",
            Self::Tutorial => "tutorial",
            Self::Resumen => "resumen_compartible",
            Self::Amigos => "ranking_amigos",
            Self::Ajustes => "settings",
            Self::Sincronizacion => "sincronizacion",
            Self::Progresion => "progresion",
            Self::EntrenadorIa => "entrenador_ia",
            Self::Usuario => "usuario",
        }
    }

    /// Etiqueta en español.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Calendario => "Calendario",
            Self::Camisetas => "Camisetas",
            Self::Canchas => "Canchas",
            Self::Botines => "Botines",
            Self::Equipos => "Equipos",
            Self::Partidos => "Partidos",
            Self::Lesiones => "Lesiones",
            Self::Estadisticas => "Estadísticas",
            Self::Logros => "Logros",
            Self::Financiamiento => "Financiamiento",
            Self::Torneos => "Torneos",
            Self::Temporadas => "Temporada",
            Self::Analisis => "Análisis",
            Self::Bienestar => "Bienestar",
            Self::Carrera => "Carrera Futbolística",
            Self::Recordatorios => "Recordatorios",
            Self::Colecciones => "Colecciones",
            Self::Records => "Records & Rankings",
            Self::Tiendas => "Tiendas",
            Self::Media => "Referencias Multimedia",
            Self::Tutorial => "Tutorial",
            Self::Resumen => "Resumen Compartible",
            Self::Amigos => "Ranking Amigos",
            Self::Ajustes => "Ajustes",
            Self::Sincronizacion => "Sincronización (PocketBase)",
            Self::Progresion => "Progresión",
            Self::EntrenadorIa => "Entrenador IA",
            Self::Usuario => "Usuario",
        }
    }

    /// Etiqueta traducida según el idioma configurado.
    #[must_use]
    pub fn etiqueta(self, idioma: Language) -> String {
        crate::i18n::t(idioma, &format!("menu_{}", self.key()), self.label()).to_string()
    }

    /// Descripción breve para el menú.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Calendario => "Partidos, lesiones y recordatorios del mes.",
            Self::Camisetas => "Catálogo de camisetas, costo, estado y sorteo.",
            Self::Canchas => "Canchas, superficies, horarios, precios y servicios.",
            Self::Botines => "Botines disponibles, predeterminado y sorteo.",
            Self::Equipos => "Equipos fijos y momentáneos con sus jugadores.",
            Self::Partidos => "Registro de partidos, wizard, filtros y derivados.",
            Self::Lesiones => "Lesiones por jugador, estado y partidos asociados.",
            Self::Estadisticas => "Métricas generales, rendimiento, canchas y goles.",
            Self::Logros => "Logros y badges con su progreso.",
            Self::Financiamiento => "Transacciones, presupuestos y alertas de gasto.",
            Self::Torneos => "Torneos, equipos, fixture, resultados y tabla.",
            Self::Temporadas => "Temporadas, fases, resumen, fatiga y comparación.",
            Self::Analisis => "Básico, evolución, comparador, Entrenador IA y química.",
            Self::Bienestar => "Bienestar físico y hábitos.",
            Self::Carrera => "Identidad, hitos, timeline y badges de carrera.",
            Self::Recordatorios => "Avisos y eventos programados.",
            Self::Colecciones => "Colecciones y objetos desbloqueables.",
            Self::Records => "Récords personales y rankings.",
            Self::Tiendas => "Tiendas y compras.",
            Self::Media => "Imágenes y referencias multimedia.",
            Self::Tutorial => "Recorrido guiado por la aplicación.",
            Self::Resumen => "Resumen compartible en TXT/CSV/JSON/HTML/MD.",
            Self::Amigos => "Ranking y comparación con amigos.",
            Self::Ajustes => "Tema, idioma, modo, backup e integridad.",
            Self::Sincronizacion => "Partidos, camisetas y botines con un servidor PocketBase.",
            Self::Progresion => "Niveles, experiencia y objetivos.",
            Self::EntrenadorIa => "Entrenador con inteligencia artificial.",
            Self::Usuario => "Perfil, contraseña y datos del usuario.",
        }
    }

    /// Si el módulo se muestra en el modo Simple.
    #[must_use]
    pub const fn in_simple_mode(self) -> bool {
        matches!(
            self,
            Self::Calendario
                | Self::Camisetas
                | Self::Canchas
                | Self::Botines
                | Self::Partidos
                | Self::Lesiones
                | Self::Tutorial
                | Self::Ajustes
                | Self::Sincronizacion
                | Self::Usuario
        )
    }

    /// Determina si el módulo es visible según el modo y los menús ocultos.
    #[must_use]
    pub fn is_visible(self, mode: Mode, hidden_menus: &[String]) -> bool {
        match mode {
            Mode::Simple => self.in_simple_mode(),
            Mode::Advanced => true,
            Mode::Custom => {
                matches!(self, Self::Ajustes | Self::Sincronizacion)
                    || !hidden_menus.iter().any(|hidden| hidden == self.key())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keys_and_labels_are_unique() {
        let mut keys: Vec<_> = Module::ALL.iter().map(|m| m.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Module::ALL.len());
        let mut labels: Vec<_> = Module::ALL.iter().map(|m| m.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Module::ALL.len());
    }

    #[test]
    fn simple_mode_keeps_essentials() {
        assert!(Module::Partidos.is_visible(Mode::Simple, &[]));
        assert!(!Module::Torneos.is_visible(Mode::Simple, &[]));
        assert!(Module::Torneos.is_visible(Mode::Advanced, &[]));
    }

    #[test]
    fn custom_mode_respects_hidden_menus_and_pins_settings() {
        let hidden = vec!["torneos".to_string()];
        assert!(!Module::Torneos.is_visible(Mode::Custom, &hidden));
        assert!(Module::Partidos.is_visible(Mode::Custom, &hidden));
        let hidden = vec!["settings".to_string(), "sincronizacion".to_string()];
        assert!(Module::Ajustes.is_visible(Mode::Custom, &hidden));
        assert!(Module::Sincronizacion.is_visible(Mode::Custom, &hidden));
    }
}
