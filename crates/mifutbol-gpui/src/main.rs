#![recursion_limit = "1024"]
// Sin consola en la versión final; en desarrollo se conserva para ver los mensajes.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod i18n;
mod modulos;
mod screens;
mod sesion;
mod sidebar;
mod textos;
mod theme;
mod vista;
mod widgets;

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;
use mifutbol_core::config::AppPaths;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

use crate::app::AppView;

#[derive(Clone)]
struct LogWriter {
    file: Arc<Mutex<File>>,
}

struct LogGuard {
    file: Arc<Mutex<File>>,
}

impl<'a> MakeWriter<'a> for LogWriter {
    type Writer = LogGuard;

    fn make_writer(&'a self) -> Self::Writer {
        LogGuard {
            file: Arc::clone(&self.file),
        }
    }
}

impl Write for LogGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("cerrojo de log envenenado"))?;
        file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("cerrojo de log envenenado"))?;
        file.flush()
    }
}

fn init_logging(path: &Path) -> anyhow::Result<()> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let writer = LogWriter {
        file: Arc::new(Mutex::new(file)),
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .init();
    Ok(())
}

fn acquire_instance_lock(path: &Path) -> anyhow::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            anyhow::bail!(
                "Ya hay una instancia de MiFutbolGPUI en ejecución (bloqueo: {})",
                path.display()
            )
        }
        Err(TryLockError::Error(error)) => Err(anyhow::Error::new(error).context(format!(
            "no se pudo bloquear la instancia ({})",
            path.display()
        ))),
    }
}

/// Los fallos inesperados quedan en el log: sin consola no se verían.
fn registrar_panicos() {
    let previo = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("fallo inesperado: {info}");
        previo(info);
    }));
}

/// Ventana mínima para lo que impide llegar al inicio de sesión.
struct ErrorDeInicio(String);

impl Render for ErrorDeInicio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .child(widgets::title(cx, "No se pudo iniciar MiFutbolGPUI"))
            .child(div().flex_1().text_sm().child(self.0.clone()))
            .child(
                div().flex().justify_end().child(
                    Button::new("cerrar")
                        .primary()
                        .label("Cerrar")
                        .on_click(|_, _, cx| cx.quit()),
                ),
            )
    }
}

fn opciones_ventana(ancho: f32, alto: f32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(80.), px(60.)),
            size: size(px(ancho), px(alto)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("MiFutbolGPUI".into()),
            ..Default::default()
        }),
        // Enlaza la ventana con la entrada de escritorio en Linux.
        app_id: Some("mifutbol-gpui".into()),
        ..Default::default()
    }
}

/// Abre la ventana; si no se puede, termina en vez de quedar en segundo plano.
fn abrir<V: Render>(
    opciones: WindowOptions,
    cx: &mut App,
    vista: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let ventana = gpui_kit::open_window(opciones, cx, vista);
    cx.spawn(async move |cx| {
        if let Err(error) = ventana.await {
            tracing::error!(%error, "no se pudo abrir la ventana");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

fn main() {
    if let Err(error) = iniciar() {
        let mensaje = format!("{error:#}");
        tracing::error!("{mensaje}");
        gpui_kit::application().run(move |cx| {
            gpui_kit::init(cx);
            abrir(opciones_ventana(560., 240.), cx, |_, cx| {
                cx.new(|_| ErrorDeInicio(mensaje))
            });
        });
    }
}

fn iniciar() -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    paths.ensure_dirs()?;
    init_logging(&paths.log_file)?;
    registrar_panicos();
    let lock_path = paths.data_dir.join("mifutbol.lock");
    let instance_lock = acquire_instance_lock(&lock_path)?;
    tracing::info!(data_dir = %paths.data_dir.display(), "iniciando MiFutbolGPUI");

    let window_paths = paths.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            app::init(cx);
            vista::init(cx);
            abrir(opciones_ventana(1220., 820.), cx, move |window, cx| {
                cx.new(|cx| AppView::new(window_paths, window, cx))
            });
        });

    drop(instance_lock);
    Ok(())
}
