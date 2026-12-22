//! Estado y lógica de la ventana principal.

use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui_kit::base::h_flex;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, set_locale};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::auth::{AuthError, ProfileStore};
use mifutbol_core::config::AppPaths;
use mifutbol_core::db::{Database, settings_repo};
use mifutbol_core::domain::inicio::InicioResumen;
use mifutbol_core::domain::{AppSettings, Language, Mode, Module, TextSize, Theme};
use mifutbol_core::services::{inicio_service, notificacion_service, perfiles_import_service};
use zeroize::Zeroizing;

use crate::i18n::{locale_code, tr, tr_fmt};
use crate::modulos::{self, Alcance, EnTexto, Res};
use crate::screens;
use crate::sesion::Sesion;
use crate::sidebar;
use crate::textos::t;
use crate::theme::apply_theme;
use crate::vista::{Vista, VistaEvento, confirmar};

actions!(mifutbol, [BusquedaGlobal]);

/// Registra los atajos de la ventana principal.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-k", BusquedaGlobal, None)]);
}

/// Pantalla activa de la ventana principal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Inicio,
    Buscar,
    Notificaciones,
    Modulo(Module),
    /// Ajustes › Datos: copias, importar, exportar, deshacer y menú.
    Datos,
}

/// Preferencias y datos del perfil que se leen al entrar o al restaurar una copia.
struct Perfil {
    settings: AppSettings,
    hidden_menus: Vec<String>,
    db_version: i64,
    tutorial_pendiente: bool,
}

impl Perfil {
    fn leer(db: &Database) -> Self {
        let tutorial_pendiente = !settings_repo::tutorial_completado(db.conn()).unwrap_or(true);
        // Se abre solo una vez; después queda en el menú.
        if tutorial_pendiente && let Err(error) = settings_repo::marcar_tutorial(db.conn()) {
            tracing::warn!(%error, "no se pudo marcar el tutorial como visto");
        }
        Self {
            settings: db.settings().unwrap_or_default(),
            hidden_menus: settings_repo::menus_ocultos(db.conn()),
            db_version: db.version().unwrap_or(0),
            tutorial_pendiente,
        }
    }
}

/// Estado de la sesión iniciada.
pub struct MainState {
    pub username: String,
    pub settings: AppSettings,
    pub sesion: Sesion,
    pub screen: Screen,
    /// Pantalla del módulo abierto; Inicio y Ajustes › General no la usan.
    pub vista: Option<Entity<Vista>>,
    pub home: Option<InicioResumen>,
    pub home_error: Option<String>,
    pub unread: i64,
    pub hidden_menus: Vec<String>,
    pub db_version: i64,
    pub settings_error: Option<String>,
    _vista_eventos: Option<Subscription>,
    refresco: Option<Task<()>>,
    guardado: Option<Task<()>>,
    _inicio: Task<()>,
}

/// Estado del formulario de inicio de sesión.
pub struct LoginState {
    pub profiles: Vec<String>,
    pub selected: Option<String>,
    pub password: Entity<InputState>,
    pub create_username: Entity<InputState>,
    pub create_password: Entity<InputState>,
    pub show_create: bool,
    /// Se recuerda entre sesiones: aquí todavía no hay un perfil del que leerlo.
    pub language: Language,
    /// MiFutbolC tiene perfiles que todavía no están aquí.
    pub importables: bool,
    /// Resultado de la importación de perfiles.
    pub notice: Vec<String>,
    pub error: Option<String>,
    /// Entrada o creación de perfil en curso: derivar la clave tarda a propósito.
    pub busy: Option<Task<()>>,
}

/// Vista raíz de la aplicación.
pub struct AppView {
    pub(crate) paths: Arc<AppPaths>,
    pub(crate) store: Option<ProfileStore>,
    pub(crate) login: LoginState,
    pub(crate) main: Option<MainState>,
    pub(crate) startup_error: Option<String>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    pub fn new(paths: AppPaths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lang = idioma_guardado(&paths.data_dir);
        set_locale(locale_code(lang));
        let (store, profiles, startup_error) = match ProfileStore::open(&paths.users_file) {
            Ok(store) => match store.list_profiles() {
                Ok(profiles) => (Some(store), profiles, None),
                Err(error) => (Some(store), Vec::new(), Some(login_error(lang, &error))),
            },
            Err(error) => (None, Vec::new(), Some(login_error(lang, &error))),
        };
        let importables = store.as_ref().is_some_and(hay_importables);
        let selected = profiles.first().cloned();
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let create_username = cx.new(|cx| InputState::new(window, cx));
        let create_password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &password,
            window,
            |this: &mut Self, _input: &Entity<InputState>, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.try_login(window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &create_username,
            window,
            |this: &mut Self, _input: &Entity<InputState>, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.login
                        .create_password
                        .update(cx, |state, cx| state.focus(window, cx));
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &create_password,
            window,
            |this: &mut Self, _input: &Entity<InputState>, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_create_profile(window, cx);
                }
            },
        ));
        Self {
            paths: Arc::new(paths),
            store,
            login: LoginState {
                profiles,
                selected,
                password,
                create_username,
                create_password,
                show_create: false,
                language: lang,
                importables,
                notice: Vec::new(),
                error: None,
                busy: None,
            },
            main: None,
            startup_error,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Contraseña escrita; se borra de memoria al soltarla.
    fn value_of(entity: &Entity<InputState>, cx: &App) -> Zeroizing<String> {
        Zeroizing::new(entity.read(cx).value().to_string())
    }

    pub(crate) fn clear_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.login
            .password
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    pub(crate) fn select_profile(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.login.selected = Some(name);
        self.login.error = None;
        self.clear_password(window, cx);
        self.login
            .password
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_create_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.login.show_create = true;
        self.login.error = None;
        self.login
            .create_username
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.login
            .create_password
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.login
            .create_username
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn close_create_form(&mut self, cx: &mut Context<Self>) {
        self.login.show_create = false;
        self.login.error = None;
        cx.notify();
    }

    /// Cambia el idioma del inicio de sesión y lo recuerda para la próxima vez.
    pub(crate) fn set_login_language(&mut self, language: Language, cx: &mut Context<Self>) {
        set_locale(locale_code(language));
        if self.login.language != language {
            self.login.language = language;
            self.login.error = None;
            let archivo = self.paths.data_dir.join(ARCHIVO_IDIOMA);
            if let Err(error) = std::fs::write(archivo, locale_code(language)) {
                tracing::warn!(%error, "no se pudo recordar el idioma");
            }
        }
        cx.notify();
    }

    /// Trae los perfiles de MiFutbolC con su contraseña y sus datos.
    pub(crate) fn import_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(origen)) = (
            self.store.clone(),
            perfiles_import_service::directorio_c_por_defecto(),
        ) else {
            return;
        };
        if self.login.busy.is_some() {
            return;
        }
        let paths = self.paths.clone();
        self.login.error = None;
        self.login.notice.clear();
        self.login.busy = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    perfiles_import_service::importar_perfiles(&store, &paths, &origen)
                })
                .await;
            this.update(cx, |this, cx| {
                this.login.busy = None;
                let lang = this.login.language;
                match resultado {
                    Ok(resumen) => {
                        let total = resumen.perfiles.len().to_string();
                        let titulo = tr_fmt(lang, "login_import_done", &[("count", &total)]);
                        this.login.notice = std::iter::once(titulo)
                            .chain(resumen.perfiles.iter().map(|(nombre, filas)| {
                                let datos =
                                    [("name", nombre.as_str()), ("rows", &filas.to_string())];
                                tr_fmt(lang, "login_import_row", &datos)
                            }))
                            .chain(resumen.advertencias)
                            .collect();
                    }
                    Err(error) => this.login.error = Some(error.to_string()),
                }
                this.reload_profiles();
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn submit_create_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.login.busy.is_some() {
            return;
        }
        let lang = self.login.language;
        let Some(store) = self.store.clone() else {
            self.login.error = Some(create_error(lang, &sin_almacen()));
            cx.notify();
            return;
        };
        let username = Self::value_of(&self.login.create_username, cx);
        let password = Self::value_of(&self.login.create_password, cx);
        self.login.error = None;
        self.login.busy = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store.create_profile(&username, &password) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.login.busy = None;
                match result {
                    Ok(profile) => {
                        this.login.show_create = false;
                        this.login.selected = Some(profile.username);
                        for input in [&this.login.create_username, &this.login.create_password] {
                            input.update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        this.reload_profiles();
                        this.clear_password(window, cx);
                        if profile.requires_password {
                            this.login
                                .password
                                .update(cx, |state, cx| state.focus(window, cx));
                        }
                    }
                    Err(error) => this.login.error = Some(create_error(lang, &error)),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn try_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.main.is_some() || self.login.busy.is_some() {
            return;
        }
        let lang = self.login.language;
        let Some(username) = self.login.selected.clone() else {
            self.login.error = Some(format!(
                "{}{}",
                tr(lang, "login_error_prefix"),
                tr(lang, "login_no_profile")
            ));
            cx.notify();
            return;
        };
        let Some(store) = self.store.clone() else {
            self.login.error = Some(login_error(lang, &sin_almacen()));
            cx.notify();
            return;
        };
        let password = Self::value_of(&self.login.password, cx);
        let paths = self.paths.clone();
        self.login.error = None;
        self.login.busy = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let profile = store
                        .authenticate(&username, &password)
                        .map_err(|error| login_error(lang, &error))?;
                    let db_path = paths.db_usuario(&profile.username);
                    let estrena = !db_path.exists();
                    let db = Database::open(&db_path).map_err(|error| {
                        format!(
                            "{}{}{error}",
                            tr(lang, "login_error_prefix"),
                            tr(lang, "err_open_db")
                        )
                    })?;
                    if estrena {
                        let ajustes = AppSettings {
                            language: lang,
                            ..AppSettings::default()
                        };
                        if let Err(error) = db.save_settings(&ajustes) {
                            tracing::warn!(%error, "no se pudo guardar el idioma del perfil");
                        }
                    }
                    let perfil = Perfil::leer(&db);
                    let sesion = Sesion {
                        db: Arc::new(Mutex::new(db)),
                        db_path,
                        paths,
                        perfil: profile.username.into(),
                        cuentas: Some(store),
                    };
                    Ok::<_, String>((sesion, perfil))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.login.busy = None;
                this.clear_password(window, cx);
                match result {
                    Ok((sesion, perfil)) => this.enter_main(sesion, perfil, window, cx),
                    Err(error) => this.login.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn enter_main(
        &mut self,
        sesion: Sesion,
        perfil: Perfil,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_login_language(perfil.settings.language, cx);
        self.login.notice.clear();
        apply_theme(&perfil.settings, Some(window), cx);
        let inicio = Self::tareas_de_entrada(sesion.clone(), window, cx);
        self.main = Some(MainState {
            username: sesion.perfil.to_string(),
            settings: perfil.settings,
            sesion,
            screen: Screen::Inicio,
            vista: None,
            home: None,
            home_error: None,
            unread: 0,
            hidden_menus: perfil.hidden_menus,
            db_version: perfil.db_version,
            settings_error: None,
            _vista_eventos: None,
            refresco: None,
            guardado: None,
            _inicio: inicio,
        });
        let primera = if perfil.tutorial_pendiente {
            Screen::Modulo(Module::Tutorial)
        } else {
            Screen::Inicio
        };
        self.open_screen(primera, None, window, cx);
    }

    /// Copia de inicio, avisos, clima y sincronización. Usan su propia conexión
    /// para no retrasar la primera pantalla.
    fn tareas_de_entrada(sesion: Sesion, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let local = sesion.clone();
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    local.aparte(|ctx| {
                        modulos::tareas_de_inicio(ctx);
                        Ok(())
                    })
                })
                .await;
            if let Err(error) = resultado {
                tracing::warn!(%error, "no se pudieron ejecutar las tareas de inicio");
            }
            this.update_in(cx, |this, window, cx| this.refresh_summary(window, cx))
                .ok();
            let red = cx
                .background_executor()
                .spawn(async move { sesion.aparte(modulos::tareas_de_red) })
                .await;
            match red {
                Ok(true) => {
                    this.update_in(cx, |this, window, cx| this.refresh_summary(window, cx))
                        .ok();
                }
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "falló una tarea de red al iniciar"),
            }
        })
    }

    pub(crate) fn logout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guard_changes(window, cx, Self::close_session);
    }

    fn close_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.main = None;
        self.login.error = None;
        self.clear_password(window, cx);
        self.reload_profiles();
        cx.notify();
    }

    fn reload_profiles(&mut self) {
        let lang = self.login.language;
        let Some(store) = self.store.clone() else {
            return;
        };
        match store.list_profiles() {
            Ok(profiles) => {
                let selected_missing = self
                    .login
                    .selected
                    .as_ref()
                    .is_none_or(|name| !profiles.contains(name));
                if selected_missing {
                    self.login.selected = profiles.first().cloned();
                }
                self.login.profiles = profiles;
                self.login.importables = hay_importables(&store);
            }
            Err(error) => {
                self.login.error = Some(login_error(lang, &error));
            }
        }
    }

    /// Ejecuta `seguir`, preguntando antes si hay un formulario con cambios.
    fn guard_changes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        seguir: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) {
        let pendiente = self.main.as_ref().and_then(|main| {
            let vista = main.vista.as_ref()?;
            vista
                .read(cx)
                .con_cambios(cx)
                .then_some(main.settings.language)
        });
        let Some(lang) = pendiente else {
            seguir(self, window, cx);
            return;
        };
        let app = cx.entity().downgrade();
        confirmar(
            lang,
            "Hay cambios sin guardar. ¿Descartarlos?",
            "Descartar",
            window,
            cx,
            move |window, cx| {
                app.update(cx, |app, cx| seguir(app, window, cx)).ok();
            },
        );
    }

    pub(crate) fn navigate(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        self.guard_changes(window, cx, move |app, window, cx| {
            app.open_screen(screen, None, window, cx);
        });
    }

    fn open_screen(
        &mut self,
        screen: Screen,
        seleccion: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.screen = screen;
        let lang = main.settings.language;
        let destino = match screen {
            Screen::Inicio | Screen::Modulo(Module::Ajustes) => None,
            Screen::Buscar => Some((modulos::busqueda(), t(lang, "Búsqueda global").to_string())),
            Screen::Notificaciones => Some((
                modulos::notificaciones(),
                t(lang, "Notificaciones").to_string(),
            )),
            Screen::Modulo(modulo) => Some((modulos::de(modulo), modulo.etiqueta(lang))),
            Screen::Datos => Some((modulos::de(Module::Ajustes), t(lang, "Datos").to_string())),
        };
        let sesion = main.sesion.clone();
        (main.vista, main._vista_eventos) = match destino {
            Some((modulo, titulo)) => {
                let vista =
                    cx.new(|cx| Vista::new(modulo, titulo, lang, sesion, seleccion, window, cx));
                if screen == Screen::Buscar {
                    vista.update(cx, |vista, cx| vista.enfocar_busqueda(window, cx));
                }
                let eventos = cx.subscribe_in(&vista, window, Self::on_vista_event);
                (Some(vista), Some(eventos))
            }
            None => {
                self.focus.focus(window, cx);
                (None, None)
            }
        };
        self.refresh_summary(window, cx);
        cx.notify();
    }

    fn on_vista_event(
        &mut self,
        _: &Entity<Vista>,
        evento: &VistaEvento,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match evento {
            VistaEvento::Cambio(Alcance::Pantalla) => self.refresh_summary(window, cx),
            VistaEvento::Cambio(Alcance::Ajustes) => self.reload_profile(window, cx),
            VistaEvento::Cambio(Alcance::CerrarSesion) => self.close_session(window, cx),
            VistaEvento::Ir(modulo, id) => {
                let seleccion = (*id > 0).then_some(*id);
                self.open_screen(Screen::Modulo(*modulo), seleccion, window, cx);
            }
        }
    }

    /// Relee en segundo plano el resumen de Inicio (si está a la vista) y los avisos.
    pub(crate) fn refresh_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        let sesion = main.sesion.clone();
        let con_inicio = main.screen == Screen::Inicio;
        main.refresco = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    sesion.con(|ctx| {
                        let conn = ctx.db.conn();
                        let sin_leer = notificacion_service::no_leidas(conn).txt()?;
                        let inicio = con_inicio
                            .then(|| inicio_service::resumen(conn).txt())
                            .transpose()?;
                        Ok((sin_leer, inicio))
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.show_summary(resultado);
                cx.notify();
            })
            .ok();
        }));
    }

    fn show_summary(&mut self, resultado: Res<(i64, Option<InicioResumen>)>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        match resultado {
            Ok((sin_leer, inicio)) => {
                main.unread = sin_leer;
                main.home_error = None;
                if inicio.is_some() {
                    main.home = inicio;
                }
            }
            Err(error) => {
                let prefijo = tr(main.settings.language, "home_unavailable");
                main.home_error = Some(format!("{prefijo}{error}"));
            }
        }
    }

    /// Relee las preferencias después de restaurar una copia o cambiar el menú.
    fn reload_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        let sesion = main.sesion.clone();
        main.guardado = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move { sesion.con(|ctx| Ok(Perfil::leer(ctx.db))) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let (Some(main), Ok(perfil)) = (this.main.as_mut(), resultado) else {
                    return;
                };
                let otro_idioma = main.settings.language != perfil.settings.language;
                main.settings = perfil.settings;
                main.hidden_menus = perfil.hidden_menus;
                main.db_version = perfil.db_version;
                let (screen, lang) = (main.screen, main.settings.language);
                apply_theme(&main.settings, Some(window), cx);
                this.set_login_language(lang, cx);
                if otro_idioma {
                    this.open_screen(screen, None, window, cx);
                } else {
                    this.refresh_summary(window, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Guarda las preferencias en segundo plano, una después de otra.
    fn persist_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        let lang = main.settings.language;
        let nuevas = main.settings.clone();
        let sesion = main.sesion.clone();
        let anterior = main.guardado.take();
        main.guardado = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(anterior) = anterior {
                anterior.await;
            }
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    sesion.con(|ctx| {
                        // Otras pantallas guardan el resto de las preferencias.
                        let actuales = ctx.db.settings().txt()?;
                        ctx.db
                            .save_settings(&AppSettings {
                                theme: nuevas.theme,
                                language: nuevas.language,
                                mode: nuevas.mode,
                                text_size: nuevas.text_size,
                                acento: nuevas.acento,
                                ..actuales
                            })
                            .txt()
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if let Some(main) = this.main.as_mut() {
                    main.settings_error = resultado
                        .err()
                        .map(|error| format!("{}{error}", tr(lang, "settings_save_error")));
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn set_theme(&mut self, theme: Theme, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.settings.theme = theme;
        apply_theme(&main.settings, Some(window), cx);
        self.persist_settings(window, cx);
    }

    pub(crate) fn set_accent(&mut self, acento: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.settings.acento = acento;
        apply_theme(&main.settings, Some(window), cx);
        self.persist_settings(window, cx);
    }

    pub(crate) fn set_text_size(
        &mut self,
        size: TextSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.settings.text_size = size;
        apply_theme(&main.settings, Some(window), cx);
        self.persist_settings(window, cx);
    }

    pub(crate) fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.settings.language = language;
        self.set_login_language(language, cx);
        self.persist_settings(window, cx);
    }

    pub(crate) fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.main.as_mut() else {
            return;
        };
        main.settings.mode = mode;
        self.persist_settings(window, cx);
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.main.is_none() {
            return screens::login::render(self, window, cx);
        }
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;
        let sidebar_element = sidebar::render(self, cx);
        let content = screens::render(self, window, cx);
        h_flex()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &BusquedaGlobal, window, cx| {
                this.navigate(Screen::Buscar, window, cx);
            }))
            .bg(background)
            .text_color(foreground)
            .child(sidebar_element)
            .child(content)
            .into_any_element()
    }
}

const ARCHIVO_IDIOMA: &str = "idioma.txt";

fn idioma_guardado(data_dir: &Path) -> Language {
    match std::fs::read_to_string(data_dir.join(ARCHIVO_IDIOMA)) {
        Ok(codigo) if codigo.trim() == locale_code(Language::English) => Language::English,
        _ => Language::Espanol,
    }
}

fn hay_importables(store: &ProfileStore) -> bool {
    perfiles_import_service::directorio_c_por_defecto()
        .is_some_and(|origen| perfiles_import_service::hay_pendientes(store, &origen))
}

fn sin_almacen() -> AuthError {
    AuthError::Io(std::io::Error::other("sin almacén"))
}

pub fn auth_error_message(language: Language, error: &AuthError) -> String {
    let key = match error {
        AuthError::EmptyUsername => "err_username_required",
        AuthError::UsernameTooLong => "err_username_too_long",
        AuthError::InvalidUsername => "err_username_invalid",
        AuthError::UserExists => "err_user_exists",
        AuthError::InvalidCredentials => "err_invalid_credentials",
        AuthError::Database(_) => "err_profile_db",
        AuthError::Io(_) => "err_profile_io",
    };
    tr(language, key).to_string()
}

fn login_error(language: Language, error: &AuthError) -> String {
    format!(
        "{}{}",
        tr(language, "login_error_prefix"),
        auth_error_message(language, error)
    )
}

fn create_error(language: Language, error: &AuthError) -> String {
    format!(
        "{}{}",
        tr(language, "create_error_prefix"),
        auth_error_message(language, error)
    )
}

#[cfg(test)]
mod tests {
    use super::auth_error_message;
    use crate::i18n::tr;
    use mifutbol_core::auth::AuthError;
    use mifutbol_core::domain::Language;

    #[test]
    fn auth_errors_map_to_catalog_keys() {
        assert_eq!(
            auth_error_message(Language::Espanol, &AuthError::EmptyUsername),
            tr(Language::Espanol, "err_username_required")
        );
        assert_eq!(
            auth_error_message(Language::English, &AuthError::InvalidCredentials),
            tr(Language::English, "err_invalid_credentials")
        );
    }
}
