//! Pantalla genérica de un módulo: pestañas, filtros, tabla, ficha y formulario.
//!
//! Dibuja lo que devuelve un [`Modulo`]. Toda consulta corre en segundo plano;
//! al reemplazar la tarea guardada se descarta la respuesta que quedó vieja.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::chart::LineChart;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{
    Column, ColumnSort, DataTable, TableDelegate, TableEvent, TableState,
};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IndexPath, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::calendario::CalendarioState;
use mifutbol_core::domain::{Language, Module, dates};

use crate::modulos::{
    Accion, Alcance, Bloque, Campo, Col, Consulta, Contenido, Ctx, EXPORTAR, Efecto, Fila, Filtro,
    Modulo, Opciones, Pide, Res, Tipo, Valores, exportar_listado,
};
use crate::sesion::Sesion;
use crate::textos::{dominio, t};
use crate::widgets;

actions!(mifutbol, [Nuevo, Buscar, Guardar, Cancelar, Recargar]);

const CONTEXTO: &str = "Vista";
/// Espera tras la última tecla antes de buscar.
const PAUSA_BUSQUEDA: Duration = Duration::from_millis(180);

/// Registra los atajos de teclado de las pantallas.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-n", Nuevo, Some(CONTEXTO)),
        KeyBinding::new("ctrl-f", Buscar, Some(CONTEXTO)),
        KeyBinding::new("ctrl-s", Guardar, Some(CONTEXTO)),
        KeyBinding::new("escape", Cancelar, Some(CONTEXTO)),
        KeyBinding::new("f5", Recargar, Some(CONTEXTO)),
    ]);
}

/// Avisos a la ventana principal.
pub enum VistaEvento {
    /// Una acción modificó datos.
    Cambio(Alcance),
    Ir(Module, i64),
}

#[derive(Clone)]
struct Opcion {
    valor: String,
    etiqueta: SharedString,
}

impl SearchableListItem for Opcion {
    type Value = String;

    fn title(&self) -> SharedString {
        self.etiqueta.clone()
    }

    fn value(&self) -> &String {
        &self.valor
    }
}

type Selector = SelectState<SearchableVec<Opcion>>;

fn nuevo_selector(
    lang: Language,
    opciones: &Opciones,
    valor: &str,
    window: &mut Window,
    cx: &mut Context<Vista>,
) -> Entity<Selector> {
    let elegido = opciones
        .iter()
        .position(|(clave, _)| clave == valor)
        .map(IndexPath::new);
    let lista = SearchableVec::new(
        opciones
            .iter()
            .map(|(valor, etiqueta)| Opcion {
                valor: valor.clone(),
                etiqueta: dominio(lang, etiqueta),
            })
            .collect::<Vec<_>>(),
    );
    let buscable = opciones.len() > 10;
    cx.new(|cx| SelectState::new(lista, elegido, window, cx).searchable(buscable))
}

/// Filas cargadas y el orden en que se muestran.
struct Tabla {
    lang: Language,
    columnas: Vec<Col>,
    filas: Vec<Fila>,
    orden: Vec<usize>,
    seleccion: Option<i64>,
}

impl Tabla {
    fn fila(&self, indice: usize) -> Option<&Fila> {
        self.filas.get(*self.orden.get(indice)?)
    }

    fn indice_de(&self, id: i64) -> Option<usize> {
        self.orden.iter().position(|&i| self.filas[i].id == id)
    }

    fn texto(&self, fila: usize, columna: usize) -> SharedString {
        let celda = self
            .fila(fila)
            .and_then(|fila| fila.celdas.get(columna))
            .map(|celda| celda.texto.clone())
            .unwrap_or_default();
        if self.columnas.get(columna).is_some_and(|col| col.traducir) {
            dominio(self.lang, &celda)
        } else {
            celda
        }
    }
}

/// Orden estable por número si la celda lo tiene; si no, por texto.
fn orden_de(filas: &[Fila], columna: usize, sentido: ColumnSort) -> Vec<usize> {
    let mut orden: Vec<usize> = (0..filas.len()).collect();
    if matches!(sentido, ColumnSort::Default) {
        return orden;
    }
    let claves: Vec<(f64, String)> = filas
        .iter()
        .map(|fila| match fila.celdas.get(columna) {
            Some(celda) => match celda.orden {
                Some(numero) => (numero, String::new()),
                None => (f64::NEG_INFINITY, celda.texto.to_lowercase()),
            },
            None => (f64::NEG_INFINITY, String::new()),
        })
        .collect();
    orden.sort_by(|&a, &b| {
        let comparacion = claves[a]
            .0
            .total_cmp(&claves[b].0)
            .then_with(|| claves[a].1.cmp(&claves[b].1));
        if matches!(sentido, ColumnSort::Descending) {
            comparacion.reverse()
        } else {
            comparacion
        }
    });
    orden
}

impl TableDelegate for Tabla {
    fn columns_count(&self, _: &App) -> usize {
        self.columnas.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.orden.len()
    }

    fn column(&self, indice: usize, _: &App) -> Column {
        let col = self.columnas[indice];
        let columna = Column::new(indice.to_string(), t(self.lang, col.titulo))
            .width(px(col.ancho))
            .sortable();
        if col.numero {
            columna.text_right()
        } else {
            columna
        }
    }

    fn perform_sort(
        &mut self,
        columna: usize,
        sentido: ColumnSort,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.orden = orden_de(&self.filas, columna, sentido);
        // La selección es un índice: hay que moverla a la nueva posición del registro.
        if let Some(indice) = self.seleccion.and_then(|id| self.indice_de(id)) {
            cx.defer_in(window, move |tabla, _, cx| {
                tabla.set_selected_row(indice, cx);
            });
        }
    }

    fn render_td(
        &mut self,
        fila: usize,
        columna: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().truncate().child(self.texto(fila, columna))
    }

    fn cell_label(&self, fila: usize, columna: usize, _: &App) -> Option<SharedString> {
        Some(self.texto(fila, columna))
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex()
            .size_full()
            .justify_center()
            .child(widgets::muted(cx, t(self.lang, "Sin registros")))
    }
}

enum Control {
    Linea(Entity<InputState>),
    Largo(Entity<TextareaState>),
    Opcion(Entity<Selector>),
    Si(bool),
    Multi(Vec<(String, SharedString, bool)>),
}

impl Control {
    fn valor(&self, cx: &App) -> String {
        match self {
            Self::Linea(estado) => estado.read(cx).value().to_string(),
            Self::Largo(estado) => estado.read(cx).value().to_string(),
            Self::Opcion(estado) => estado
                .read(cx)
                .selected_value()
                .cloned()
                .unwrap_or_default(),
            Self::Si(valor) => if *valor { "1" } else { "0" }.to_string(),
            Self::Multi(lista) => lista
                .iter()
                .filter(|(_, _, marcado)| *marcado)
                .map(|(valor, _, _)| valor.as_str())
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// Campo del formulario abierto; `campo.valor` conserva el valor inicial.
struct CampoVivo {
    campo: Campo,
    control: Control,
}

struct Formulario {
    accion: Accion,
    id: Option<i64>,
    campos: Vec<CampoVivo>,
    error: Option<SharedString>,
}

impl Formulario {
    fn visible(&self, campo: &Campo, cx: &App) -> bool {
        campo.solo_si.is_none_or(|(clave, valores)| {
            self.campos
                .iter()
                .find(|otro| otro.campo.clave == clave)
                .is_some_and(|otro| valores.contains(&otro.control.valor(cx).as_str()))
        })
    }

    /// Valores de los campos visibles; los ocultos llegan vacíos al módulo.
    fn valores(&self, cx: &App) -> Valores {
        Valores(
            self.campos
                .iter()
                .filter(|vivo| self.visible(&vivo.campo, cx))
                .map(|vivo| (vivo.campo.clave, vivo.control.valor(cx)))
                .collect(),
        )
    }

    fn modificado(&self, cx: &App) -> bool {
        self.campos
            .iter()
            .any(|vivo| vivo.control.valor(cx) != vivo.campo.valor)
    }
}

pub struct Vista {
    modulo: &'static dyn Modulo,
    titulo: SharedString,
    lang: Language,
    sesion: Sesion,
    consulta: Consulta,
    contenido: Contenido,
    tabla: Entity<TableState<Tabla>>,
    buscar: Entity<InputState>,
    filtros: Vec<(Filtro, Entity<Selector>, Subscription)>,
    seleccion: Option<i64>,
    ficha: Vec<Bloque>,
    resultado: Vec<Bloque>,
    formulario: Option<Formulario>,
    error: Option<SharedString>,
    foco: FocusHandle,
    carga: Option<Task<()>>,
    carga_ficha: Option<Task<()>>,
    /// Acción en curso; mientras exista no se lanza otra.
    ocupado: Option<Task<()>>,
    _suscripciones: Vec<Subscription>,
}

impl EventEmitter<VistaEvento> for Vista {}

impl Vista {
    pub fn new(
        modulo: &'static dyn Modulo,
        titulo: impl Into<SharedString>,
        lang: Language,
        sesion: Sesion,
        seleccion: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let delegado = Tabla {
            lang,
            columnas: Vec::new(),
            filas: Vec::new(),
            orden: Vec::new(),
            seleccion: None,
        };
        let tabla = cx.new(|cx| {
            TableState::new(delegado, window, cx)
                .col_movable(false)
                .col_selectable(false)
        });
        let buscar = cx.new(|cx| InputState::new(window, cx).placeholder(t(lang, "Buscar…")));
        let suscripciones = vec![
            cx.subscribe_in(&tabla, window, Self::evento_tabla),
            cx.subscribe_in(
                &buscar,
                window,
                |this: &mut Self, estado, evento: &InputEvent, window, cx| {
                    let texto = estado.read(cx).value().to_string();
                    if matches!(evento, InputEvent::Change) && texto != this.consulta.texto {
                        this.consulta.texto = texto;
                        this.recargar_tras(PAUSA_BUSQUEDA, window, cx);
                    }
                },
            ),
        ];
        let foco = cx.focus_handle();
        foco.focus(window, cx);
        let mut vista = Self {
            modulo,
            titulo: titulo.into(),
            lang,
            sesion,
            consulta: Consulta::default(),
            contenido: Contenido::default(),
            tabla,
            buscar,
            filtros: Vec::new(),
            seleccion,
            ficha: Vec::new(),
            resultado: Vec::new(),
            formulario: None,
            error: None,
            foco,
            carga: None,
            carga_ficha: None,
            ocupado: None,
            _suscripciones: suscripciones,
        };
        vista.recargar(window, cx);
        vista
    }

    /// Hay un formulario abierto con cambios que se perderían al salir.
    pub fn con_cambios(&self, cx: &App) -> bool {
        self.formulario
            .as_ref()
            .is_some_and(|formulario| formulario.modificado(cx))
    }

    pub fn enfocar_busqueda(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.buscar
            .update(cx, |estado, cx| estado.focus(window, cx));
    }

    pub fn recargar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recargar_tras(Duration::ZERO, window, cx);
    }

    fn recargar_tras(&mut self, pausa: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let modulo = self.modulo;
        let sesion = self.sesion.clone();
        let consulta = self.consulta.clone();
        self.carga = Some(cx.spawn_in(window, async move |this, cx| {
            if !pausa.is_zero() {
                cx.background_executor().timer(pausa).await;
            }
            let resultado = cx
                .background_executor()
                .spawn(async move { sesion.con(|ctx| modulo.cargar(ctx, &consulta)) })
                .await;
            this.update_in(cx, |vista, window, cx| {
                vista.carga = None;
                vista.mostrar(resultado, window, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    fn mostrar(&mut self, resultado: Res<Contenido>, window: &mut Window, cx: &mut Context<Self>) {
        let mut contenido = match resultado {
            Ok(contenido) => contenido,
            Err(error) => {
                self.error = Some(dominio(self.lang, &error));
                cx.notify();
                return;
            }
        };
        self.error = None;
        self.actualizar_filtros(std::mem::take(&mut contenido.filtros), window, cx);
        let columnas = std::mem::take(&mut contenido.columnas);
        let filas = std::mem::take(&mut contenido.filas);
        self.contenido = contenido;
        self.seleccion = self
            .seleccion
            .filter(|id| filas.iter().any(|fila| fila.id == *id));
        let seleccion = self.seleccion;
        self.tabla.update(cx, |tabla, cx| {
            let delegado = tabla.delegate_mut();
            delegado.orden = (0..filas.len()).collect();
            delegado.filas = filas;
            delegado.columnas = columnas;
            delegado.seleccion = seleccion;
            let indice = seleccion.and_then(|id| delegado.indice_de(id));
            tabla.refresh(cx);
            match indice {
                Some(indice) => {
                    tabla.set_selected_row(indice, cx);
                    tabla.scroll_to_row(indice, cx);
                }
                None => tabla.clear_selection(cx),
            }
        });
        if seleccion.is_none() {
            self.vaciar_ficha();
        }
        cx.notify();
    }

    fn actualizar_filtros(
        &mut self,
        nuevos: Vec<Filtro>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for filtro in &nuevos {
            self.consulta.fijar(filtro.clave, filtro.valor.clone());
        }
        let iguales = nuevos.len() == self.filtros.len()
            && nuevos
                .iter()
                .zip(&self.filtros)
                .all(|(nuevo, (viejo, _, _))| {
                    nuevo.clave == viejo.clave && nuevo.opciones == viejo.opciones
                });
        if iguales {
            for (nuevo, (viejo, estado, _)) in nuevos.into_iter().zip(&mut self.filtros) {
                if estado.read(cx).selected_value() != Some(&nuevo.valor) {
                    estado.update(cx, |estado, cx| {
                        estado.set_selected_value(&nuevo.valor, window, cx);
                    });
                }
                *viejo = nuevo;
            }
            return;
        }
        let lang = self.lang;
        self.filtros = nuevos
            .into_iter()
            .map(|filtro| {
                let estado = nuevo_selector(lang, &filtro.opciones, &filtro.valor, window, cx);
                let clave = filtro.clave;
                let suscripcion = cx.subscribe_in(
                    &estado,
                    window,
                    move |this: &mut Self,
                          _,
                          evento: &SelectEvent<SearchableVec<Opcion>>,
                          window,
                          cx| {
                        let SelectEvent::Confirm(valor) = evento;
                        this.consulta
                            .fijar(clave, valor.clone().unwrap_or_default());
                        this.recargar(window, cx);
                    },
                );
                (filtro, estado, suscripcion)
            })
            .collect();
    }

    fn evento_tabla(
        &mut self,
        tabla: &Entity<TableState<Tabla>>,
        evento: &TableEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match evento {
            TableEvent::SelectRow(indice) => {
                let id = tabla.read(cx).delegate().fila(*indice).map(|fila| fila.id);
                self.seleccion = id;
                tabla.update(cx, |tabla, _| tabla.delegate_mut().seleccion = id);
                self.cargar_ficha(window, cx);
                cx.notify();
            }
            TableEvent::DoubleClickedRow(_) => {
                let abrir = self
                    .contenido
                    .acciones
                    .iter()
                    .find(|accion| accion.fila && matches!(accion.clave, "abrir" | "editar"))
                    .copied();
                if let Some(accion) = abrir {
                    self.pedir(accion, window, cx);
                }
            }
            _ => {}
        }
    }

    fn cargar_ficha(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (true, Some(id)) = (self.contenido.ficha, self.seleccion) else {
            self.vaciar_ficha();
            return;
        };
        let modulo = self.modulo;
        let sesion = self.sesion.clone();
        let consulta = self.consulta.clone();
        self.carga_ficha = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move { sesion.con(|ctx| modulo.detalle(ctx, &consulta, id)) })
                .await;
            this.update(cx, |vista, cx| {
                vista.ficha = resultado.unwrap_or_else(|error| vec![Bloque::Texto(error)]);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Quita la ficha y descarta la que esté en camino.
    fn vaciar_ficha(&mut self) {
        self.ficha.clear();
        self.carga_ficha = None;
    }

    fn cambiar_pestana(&mut self, indice: usize, window: &mut Window, cx: &mut Context<Self>) {
        // Un formulario en camino pertenece a la pestaña que lo pidió.
        if indice == self.consulta.pestana || self.ocupado.is_some() {
            return;
        }
        self.consulta = Consulta {
            pestana: indice,
            ..Consulta::default()
        };
        self.seleccion = None;
        self.vaciar_ficha();
        self.resultado.clear();
        self.filtros.clear();
        self.contenido = Contenido::default();
        self.buscar
            .update(cx, |estado, cx| estado.set_value("", window, cx));
        self.recargar(window, cx);
    }

    /// Punto de entrada de toda acción: confirma, pide archivo o formulario, y ejecuta.
    fn pedir(&mut self, accion: Accion, window: &mut Window, cx: &mut Context<Self>) {
        if self.ocupado.is_some() || (accion.fila && self.seleccion.is_none()) {
            return;
        }
        let Some(pregunta) = accion.confirmar else {
            self.pedir_datos(accion, window, cx);
            return;
        };
        let vista = cx.entity().downgrade();
        confirmar(
            self.lang,
            pregunta,
            accion.etiqueta,
            window,
            cx,
            move |window, cx| {
                vista
                    .update(cx, |vista, cx| vista.pedir_datos(accion, window, cx))
                    .ok();
            },
        );
    }

    fn pedir_datos(&mut self, accion: Accion, window: &mut Window, cx: &mut Context<Self>) {
        match accion.pide {
            Pide::Nada => self.lanzar(accion, self.seleccion, Valores::default(), window, cx),
            Pide::Formulario => self.abrir_formulario(accion, window, cx),
            Pide::Archivo => {
                let id = self.seleccion;
                Self::elegir_archivo(window, cx, move |vista, ruta, window, cx| {
                    let valores = Valores(vec![("archivo", ruta.display().to_string())]);
                    vista.lanzar(accion, id, valores, window, cx);
                });
            }
        }
    }

    fn elegir_archivo(
        window: &mut Window,
        cx: &mut Context<Self>,
        seguir: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let respuesta = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(rutas))) = respuesta.await else {
                return;
            };
            if let Some(ruta) = rutas.into_iter().next() {
                this.update_in(cx, |vista, window, cx| seguir(vista, ruta, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn abrir_formulario(&mut self, accion: Accion, window: &mut Window, cx: &mut Context<Self>) {
        let modulo = self.modulo;
        let sesion = self.sesion.clone();
        let consulta = self.consulta.clone();
        let id = if accion.fila { self.seleccion } else { None };
        self.ocupado = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    sesion.con(|ctx| modulo.formulario(ctx, &consulta, accion.clave, id))
                })
                .await;
            this.update_in(cx, |vista, window, cx| {
                vista.ocupado = None;
                match resultado {
                    Ok(campos) => vista.montar_formulario(accion, id, campos, window, cx),
                    Err(error) => vista.fallar(error, window, cx),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn montar_formulario(
        &mut self,
        accion: Accion,
        id: Option<i64>,
        campos: Vec<Campo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        let campos: Vec<CampoVivo> = campos
            .into_iter()
            .map(|mut campo| {
                let valor = campo.valor.clone();
                let control = match &campo.tipo {
                    Tipo::Texto | Tipo::Archivo => Control::Linea(
                        cx.new(|cx| InputState::new(window, cx).default_value(valor)),
                    ),
                    Tipo::Clave => {
                        Control::Linea(cx.new(|cx| InputState::new(window, cx).masked(true)))
                    }
                    Tipo::Largo => Control::Largo(
                        cx.new(|cx| TextareaState::new(window, cx).rows(3).default_value(valor)),
                    ),
                    Tipo::Si => Control::Si(valor == "1"),
                    Tipo::Opcion(opciones) => {
                        let estado = nuevo_selector(lang, opciones, &valor, window, cx);
                        // Otros campos pueden depender de esta elección.
                        cx.observe(&estado, |_, _, cx| cx.notify()).detach();
                        Control::Opcion(estado)
                    }
                    Tipo::Multi(opciones) => Control::Multi(
                        opciones
                            .iter()
                            .map(|(clave, etiqueta)| {
                                let marcado = valor.split(',').any(|v| v == clave);
                                (clave.clone(), dominio(lang, etiqueta), marcado)
                            })
                            .collect(),
                    ),
                };
                // El valor inicial, tal como lo devuelve el control, detecta cambios.
                campo.valor = control.valor(cx);
                CampoVivo { campo, control }
            })
            .collect();
        let primero = campos.iter().find_map(|vivo| match &vivo.control {
            Control::Linea(estado) => Some(estado.clone()),
            _ => None,
        });
        self.formulario = Some(Formulario {
            accion,
            id,
            campos,
            error: None,
        });
        match primero {
            Some(estado) => estado.update(cx, |estado, cx| estado.focus(window, cx)),
            None => self.foco.focus(window, cx),
        }
    }

    fn guardar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(formulario), None) = (&self.formulario, &self.ocupado) {
            let (accion, id) = (formulario.accion, formulario.id);
            let valores = formulario.valores(cx);
            self.lanzar(accion, id, valores, window, cx);
        }
    }

    fn cancelar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.formulario.is_none() {
            self.resultado.clear();
            cx.notify();
        } else if self.con_cambios(cx) {
            let vista = cx.entity().downgrade();
            confirmar(
                self.lang,
                "Hay cambios sin guardar. ¿Descartarlos?",
                "Descartar",
                window,
                cx,
                move |window, cx| {
                    vista
                        .update(cx, |vista, cx| vista.cerrar_formulario(window, cx))
                        .ok();
                },
            );
        } else {
            self.cerrar_formulario(window, cx);
        }
    }

    fn cerrar_formulario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.formulario = None;
        self.foco.focus(window, cx);
        cx.notify();
    }

    fn lanzar(
        &mut self,
        accion: Accion,
        id: Option<i64>,
        valores: Valores,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modulo = self.modulo;
        let sesion = self.sesion.clone();
        let consulta = self.consulta.clone();
        let titulo = self.titulo.clone();
        self.ocupado = Some(cx.spawn_in(window, async move |this, cx| {
            let resultado = cx
                .background_executor()
                .spawn(async move {
                    let trabajo = |ctx: &mut Ctx| {
                        if accion.clave == EXPORTAR.clave {
                            exportar_listado(modulo, ctx, &consulta, &titulo)
                        } else {
                            modulo.ejecutar(ctx, &consulta, accion.clave, id, &valores)
                        }
                    };
                    if accion.red {
                        sesion.aparte(trabajo)
                    } else {
                        sesion.con(trabajo)
                    }
                })
                .await;
            this.update_in(cx, |vista, window, cx| {
                vista.ocupado = None;
                match resultado {
                    Ok(efecto) => vista.aplicar(efecto, window, cx),
                    Err(error) => vista.fallar(error, window, cx),
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn fallar(&mut self, error: String, window: &mut Window, cx: &mut Context<Self>) {
        let error = dominio(self.lang, &error);
        match &mut self.formulario {
            Some(formulario) => formulario.error = Some(error),
            None => window.push_notification(Notification::error(error), cx),
        }
        cx.notify();
    }

    fn aplicar(&mut self, efecto: Efecto, window: &mut Window, cx: &mut Context<Self>) {
        if self.formulario.is_some() {
            self.cerrar_formulario(window, cx);
        }
        self.resultado = efecto.bloques;
        if !efecto.mensaje.is_empty() {
            let mensaje = dominio(self.lang, &efecto.mensaje);
            window.push_notification(Notification::success(mensaje), cx);
        }
        if let Some(ruta) = &efecto.abrir {
            cx.open_with_system(ruta);
        }
        if let Some(url) = &efecto.url {
            cx.open_url(url);
        }
        for (clave, valor) in efecto.filtros {
            self.consulta.fijar(clave, valor);
        }
        cx.emit(VistaEvento::Cambio(efecto.alcance));
        match efecto.ir {
            Some((modulo, id)) => cx.emit(VistaEvento::Ir(modulo, id)),
            None => self.recargar(window, cx),
        }
    }

    // --- Dibujo -----------------------------------------------------------

    fn boton(&self, accion: Accion, cx: &mut Context<Self>) -> Button {
        let boton = Button::new(accion.clave)
            .label(t(self.lang, accion.etiqueta))
            .disabled(self.ocupado.is_some() || (accion.fila && self.seleccion.is_none()))
            .on_click(cx.listener(move |vista, _, window, cx| vista.pedir(accion, window, cx)));
        match accion.clave {
            "crear" => boton.primary(),
            "eliminar" => boton.danger().outline(),
            _ => boton.outline(),
        }
    }

    fn botones(&self, fila: bool, cx: &mut Context<Self>) -> Vec<Button> {
        self.contenido
            .acciones
            .iter()
            .filter(|accion| accion.fila == fila)
            .map(|accion| self.boton(*accion, cx))
            .collect()
    }

    fn render_cabecera(&self, cx: &mut Context<Self>) -> Div {
        let estado = if self.carga.is_some() || self.ocupado.is_some() {
            t(self.lang, "Trabajando…")
        } else {
            ""
        };
        let mut botones = self.botones(false, cx);
        if !self.tabla.read(cx).delegate().filas.is_empty() {
            botones.push(self.boton(EXPORTAR, cx));
        }
        h_flex()
            .w_full()
            .flex_shrink_0()
            .justify_between()
            .items_center()
            .gap_4()
            .child(
                h_flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_3()
                    .child(widgets::title(cx, self.titulo.clone()))
                    .child(widgets::caption(cx, estado)),
            )
            .child(h_flex().flex_wrap().justify_end().gap_2().children(botones))
    }

    fn render_pestanas(&self, cx: &mut Context<Self>) -> Option<TabBar> {
        let pestanas = self.modulo.pestanas();
        (pestanas.len() > 1).then(|| {
            TabBar::new("pestanas")
                .underline()
                .menu(pestanas.len() > 8)
                .selected_index(self.consulta.pestana)
                .children(
                    pestanas
                        .iter()
                        .map(|nombre| Tab::new().label(t(self.lang, nombre))),
                )
                .on_click(cx.listener(|vista, indice: &usize, window, cx| {
                    vista.cambiar_pestana(*indice, window, cx);
                }))
        })
    }

    fn render_filtros(&self, cx: &mut Context<Self>) -> Option<Div> {
        let de_fila = self.botones(true, cx);
        if !self.contenido.buscable && self.filtros.is_empty() && de_fila.is_empty() {
            return None;
        }
        let mut barra = h_flex()
            .w_full()
            .flex_shrink_0()
            .flex_wrap()
            .items_end()
            .gap_2();
        if self.contenido.buscable {
            let entrada = Input::new(&self.buscar).id("buscar").cleanable(true);
            barra = barra.child(div().w(px(240.)).child(entrada));
        }
        for (filtro, estado, _) in &self.filtros {
            let etiqueta = t(self.lang, filtro.etiqueta);
            barra = barra.child(
                v_flex()
                    .gap_0p5()
                    .w(px(190.))
                    .child(widgets::caption(cx, etiqueta))
                    .child(
                        Select::new(estado)
                            .id(filtro.clave)
                            .accessibility_label(etiqueta)
                            .placeholder(t(self.lang, "Sin opciones")),
                    ),
            );
        }
        Some(
            barra.child(
                h_flex()
                    .ml_auto()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .children(de_fila),
            ),
        )
    }

    fn render_tarjetas(&self, cx: &App) -> Option<Div> {
        let tarjetas = &self.contenido.tarjetas;
        (!tarjetas.is_empty()).then(|| {
            h_flex()
                .w_full()
                .flex_shrink_0()
                .flex_wrap()
                .gap_3()
                .children(tarjetas.iter().map(|(etiqueta, valor)| {
                    div()
                        .px_4()
                        .py_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().secondary)
                        .child(widgets::stat(
                            cx,
                            t(self.lang, etiqueta),
                            dominio(self.lang, valor),
                        ))
                }))
        })
    }

    fn render_resultado(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (!self.resultado.is_empty()).then(|| {
            let cerrar = Button::new("cerrar-resultado")
                .label(t(self.lang, "Cerrar"))
                .outline()
                .on_click(cx.listener(|vista, _, _, cx| {
                    vista.resultado.clear();
                    cx.notify();
                }));
            div()
                .id("panel-resultado")
                .w_full()
                .flex_shrink_0()
                .max_h(px(340.))
                .overflow_y_scroll()
                .p_4()
                .rounded(px(10.))
                .border_1()
                .border_color(cx.theme().primary)
                .child(h_flex().justify_end().child(cerrar))
                .child(render_bloques(self.lang, &self.resultado, cx))
        })
    }

    fn render_calendario(&self, mes: &CalendarioState, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let mut cuadricula = div().grid().grid_cols(7).gap_1().w_full();
        for nombre in ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"] {
            cuadricula = cuadricula.child(widgets::caption(cx, t(lang, nombre)).text_center());
        }
        for _ in 0..dates::dia_semana_desde_lunes(mes.primer_dia()) {
            cuadricula = cuadricula.child(div());
        }
        for dia in 1..=mes.dias_del_mes() {
            let eventos = mes
                .eventos
                .iter()
                .filter(|evento| u32::try_from(evento.fecha.day()) == Ok(dia))
                .count();
            let boton = Button::new(("dia", dia as usize))
                .label(if eventos == 0 {
                    dia.to_string()
                } else {
                    format!("{dia} ({eventos})")
                })
                .w_full()
                .on_click(cx.listener(move |vista, _, window, cx| {
                    vista.consulta.fijar("dia", dia.to_string());
                    vista.recargar(window, cx);
                }));
            cuadricula = cuadricula.child(if dia == mes.dia {
                boton.primary()
            } else if eventos > 0 {
                boton.outline()
            } else {
                boton.ghost()
            });
        }
        let anterior = Self::boton_mes("mes-anterior", "‹", mes, -1, cx);
        let siguiente = Self::boton_mes("mes-siguiente", "›", mes, 1, cx);
        let nombre = format!("{:02}/{}", mes.month, mes.year);
        v_flex()
            .w_full()
            .flex_shrink_0()
            .gap_2()
            .p_3()
            .rounded(px(10.))
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(anterior)
                    .child(widgets::title(cx, nombre))
                    .child(siguiente),
            )
            .child(cuadricula)
    }

    fn boton_mes(
        id: &'static str,
        etiqueta: &'static str,
        mes: &CalendarioState,
        delta: i32,
        cx: &mut Context<Self>,
    ) -> Button {
        let mut destino = CalendarioState {
            year: mes.year,
            month: mes.month,
            dia: 1,
            eventos: Vec::new(),
        };
        destino.mover_mes(delta);
        let clave = format!("{:04}-{:02}", destino.year, destino.month);
        Button::new(id)
            .label(etiqueta)
            .outline()
            .on_click(cx.listener(move |vista, _, window, cx| {
                vista.consulta.fijar("mes", clave.clone());
                vista.consulta.fijar("dia", "1".to_string());
                vista.recargar(window, cx);
            }))
    }

    fn render_listado(&self, cx: &mut Context<Self>) -> Div {
        let hay_tabla = !self.tabla.read(cx).delegate().columnas.is_empty();
        let mut cuerpo = v_flex()
            .size_full()
            .p_6()
            .gap_3()
            .child(self.render_cabecera(cx))
            .children(self.render_pestanas(cx))
            .children(
                self.error
                    .clone()
                    .map(|error| widgets::error_text(cx, error)),
            )
            .children(self.render_resultado(cx))
            .children(self.render_tarjetas(cx))
            .children(self.render_filtros(cx));
        if let Some(mes) = &self.contenido.calendario {
            cuerpo = cuerpo.child(self.render_calendario(mes, cx));
        }
        if hay_tabla {
            let tabla = DataTable::new(&self.tabla).stripe(true);
            let mut fila = h_flex()
                .w_full()
                .flex_1()
                .min_h(px(160.))
                .gap_3()
                .child(div().flex_1().min_w_0().h_full().child(tabla));
            if !self.ficha.is_empty() && self.seleccion.is_some() {
                fila = fila.child(
                    div()
                        .id("ficha")
                        .w(px(340.))
                        .h_full()
                        .flex_shrink_0()
                        .overflow_y_scroll()
                        .p_4()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().secondary)
                        .child(render_bloques(self.lang, &self.ficha, cx)),
                );
            }
            cuerpo = cuerpo.child(fila);
        }
        if !self.contenido.bloques.is_empty() {
            cuerpo = cuerpo.child(
                div()
                    .id("bloques")
                    .w_full()
                    .flex_1()
                    .min_h(px(120.))
                    .overflow_y_scroll()
                    .child(render_bloques(self.lang, &self.contenido.bloques, cx)),
            );
        }
        cuerpo
    }

    fn render_campo(&self, indice: usize, vivo: &CampoVivo, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let clave = vivo.campo.clave;
        let etiqueta = t(lang, vivo.campo.etiqueta);
        let mut caja = v_flex().gap_1();
        caja = if matches!(vivo.campo.tipo, Tipo::Largo | Tipo::Multi(_)) {
            caja.w_full()
        } else {
            caja.w(px(270.))
        };
        if !matches!(vivo.control, Control::Si(_)) {
            caja = caja.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(etiqueta),
            );
        }
        let caja = match &vivo.control {
            Control::Linea(estado) => {
                let mut entrada = Input::new(estado).id(clave).aria_label(etiqueta);
                if vivo.campo.tipo == Tipo::Clave {
                    entrada = entrada.mask_toggle();
                }
                let mut fila = h_flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_1().child(entrada));
                if vivo.campo.tipo == Tipo::Archivo {
                    let destino = estado.clone();
                    fila = fila.child(
                        Button::new(("examinar", indice))
                            .label(t(lang, "Examinar…"))
                            .outline()
                            .on_click(cx.listener(move |_, _, window, cx| {
                                let destino = destino.clone();
                                Self::elegir_archivo(window, cx, move |_, ruta, window, cx| {
                                    destino.update(cx, |estado, cx| {
                                        estado.set_value(ruta.display().to_string(), window, cx);
                                    });
                                });
                            })),
                    );
                }
                caja.child(fila)
            }
            Control::Largo(estado) => caja.child(Textarea::new(estado).aria_label(etiqueta)),
            Control::Opcion(estado) => caja.child(
                Select::new(estado)
                    .id(clave)
                    .accessibility_label(etiqueta)
                    .placeholder(t(lang, "Elegir…")),
            ),
            Control::Si(valor) => {
                caja.child(Switch::new(clave).label(etiqueta).checked(*valor).on_click(
                    cx.listener(move |vista, marcado: &bool, _, cx| {
                        if let Some(formulario) = &mut vista.formulario {
                            formulario.campos[indice].control = Control::Si(*marcado);
                        }
                        cx.notify();
                    }),
                ))
            }
            Control::Multi(lista) => {
                let mut casillas = h_flex().flex_wrap().gap_4();
                for (opcion, (_, nombre, marcado)) in lista.iter().enumerate() {
                    casillas = casillas.child(
                        Checkbox::new(format!("{clave}-{opcion}"))
                            .label(nombre.clone())
                            .checked(*marcado)
                            .on_click(cx.listener(move |vista, marcado: &bool, _, cx| {
                                if let Some(formulario) = &mut vista.formulario
                                    && let Control::Multi(lista) =
                                        &mut formulario.campos[indice].control
                                {
                                    lista[opcion].2 = *marcado;
                                }
                                cx.notify();
                            })),
                    );
                }
                caja.child(casillas)
            }
        };
        if vivo.campo.ayuda.is_empty() {
            caja
        } else {
            caja.child(widgets::caption(cx, dominio(lang, &vivo.campo.ayuda)))
        }
    }

    fn render_formulario(&self, formulario: &Formulario, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let nuevo_grupo = || h_flex().w_full().flex_wrap().items_start().gap_4();
        let mut secciones = v_flex().w_full().max_w(px(1180.)).gap_4();
        let mut grupo = nuevo_grupo();
        for (indice, vivo) in formulario.campos.iter().enumerate() {
            if !vivo.campo.seccion.is_empty() {
                secciones = secciones.child(grupo);
                grupo = nuevo_grupo().child(
                    div()
                        .w_full()
                        .pt_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .font_weight(FontWeight::BOLD)
                        .child(t(lang, vivo.campo.seccion)),
                );
            }
            if formulario.visible(&vivo.campo, cx) {
                grupo = grupo.child(self.render_campo(indice, vivo, cx));
            }
        }
        let ocupado = self.ocupado.is_some();
        let cancelar = Button::new("form-cancelar")
            .label(t(lang, "Cancelar"))
            .outline()
            .on_click(cx.listener(|vista, _, window, cx| vista.cancelar(window, cx)));
        let guardar = Button::new("form-guardar")
            .label(t(lang, "Guardar"))
            .primary()
            .disabled(ocupado)
            .loading(ocupado)
            .on_click(cx.listener(|vista, _, window, cx| vista.guardar(window, cx)));
        let titulo = format!("{} · {}", self.titulo, t(lang, formulario.accion.etiqueta));
        v_flex()
            .size_full()
            .p_6()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .justify_between()
                    .items_center()
                    .child(widgets::title(cx, titulo))
                    .child(h_flex().gap_2().child(cancelar).child(guardar)),
            )
            .children(
                formulario
                    .error
                    .clone()
                    .map(|error| widgets::error_text(cx, error)),
            )
            .child(
                div()
                    .id("formulario")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(secciones.child(grupo)),
            )
    }
}

/// Pregunta antes de una acción que no se puede dar por sentada.
pub fn confirmar(
    lang: Language,
    pregunta: &'static str,
    aceptar: &'static str,
    window: &mut Window,
    cx: &mut App,
    seguir: impl Fn(&mut Window, &mut App) + Clone + 'static,
) {
    window.open_alert_dialog(cx, move |dialogo, _, _| {
        let seguir = seguir.clone();
        dialogo
            .confirm()
            .title(t(lang, "Confirmar"))
            .description(t(lang, pregunta))
            .ok_text(t(lang, aceptar))
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(t(lang, "Cancelar"))
            .on_ok(move |_, window, cx| {
                seguir(window, cx);
                true
            })
    });
}

fn render_bloques(lang: Language, bloques: &[Bloque], cx: &App) -> Div {
    // Más ancho separa demasiado cada dato de su valor.
    let mut pila = v_flex().w_full().max_w(px(760.)).gap_2();
    for (indice, bloque) in bloques.iter().enumerate() {
        pila = pila.child(render_bloque(lang, indice, bloque, cx));
    }
    pila
}

fn render_bloque(lang: Language, indice: usize, bloque: &Bloque, cx: &App) -> AnyElement {
    match bloque {
        Bloque::Titulo(texto) => div()
            .pt_2()
            .font_weight(FontWeight::BOLD)
            .child(dominio(lang, texto))
            .into_any_element(),
        Bloque::Texto(texto) => div()
            .text_sm()
            .child(dominio(lang, texto))
            .into_any_element(),
        Bloque::Dato(etiqueta, valor) => h_flex()
            .w_full()
            .justify_between()
            .items_start()
            .gap_3()
            .text_sm()
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(cx.theme().muted_foreground)
                    .child(t(lang, etiqueta)),
            )
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(dominio(lang, valor)),
            )
            .into_any_element(),
        Bloque::Barras(datos) => {
            let mayor = datos.iter().map(|(_, valor)| *valor).fold(0.0, f64::max);
            render_barras(lang, datos, mayor, cx).into_any_element()
        }
        Bloque::Escala(datos, maximo) => render_barras(lang, datos, *maximo, cx).into_any_element(),
        Bloque::Linea(datos) => {
            let grafico = LineChart::new(datos.clone())
                .id(("linea", indice))
                .x(|punto: &(String, f64)| SharedString::from(punto.0.clone()))
                .y(|punto: &(String, f64)| punto.1)
                .stroke(cx.theme().primary)
                .dot();
            div().w_full().h(px(220.)).child(grafico).into_any_element()
        }
        Bloque::Imagen(ruta) => img(ruta.clone())
            .w_full()
            .max_h(px(260.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn render_barras(lang: Language, datos: &[(String, f64)], maximo: f64, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap_1()
        .children(datos.iter().map(|(etiqueta, valor)| {
            let proporcion = if maximo > 0.0 {
                (valor / maximo).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let numero = if valor.fract() == 0.0 {
                format!("{valor:.0}")
            } else {
                format!("{valor:.2}")
            };
            let barra = div()
                .h_full()
                .w(relative(proporcion))
                .rounded(px(6.))
                .bg(cx.theme().primary);
            h_flex()
                .w_full()
                .items_center()
                .gap_3()
                .text_sm()
                .child(
                    div()
                        .w(relative(0.35))
                        .max_w(px(170.))
                        .truncate()
                        .child(dominio(lang, etiqueta)),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(12.))
                        .rounded(px(6.))
                        .bg(cx.theme().primary.opacity(0.15))
                        .child(barra),
                )
                .child(div().w(px(64.)).text_right().child(numero))
        }))
}

impl Render for Vista {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cuerpo = match &self.formulario {
            Some(formulario) => self.render_formulario(formulario, cx),
            None => self.render_listado(cx),
        };
        cuerpo
            .key_context(CONTEXTO)
            .track_focus(&self.foco)
            .on_action(cx.listener(|vista, _: &Nuevo, window, cx| {
                let crear = vista
                    .contenido
                    .acciones
                    .iter()
                    .find(|accion| accion.clave == "crear")
                    .copied();
                if let (None, Some(accion)) = (&vista.formulario, crear) {
                    vista.pedir(accion, window, cx);
                }
            }))
            .on_action(cx.listener(|vista, _: &Buscar, window, cx| {
                if vista.formulario.is_none() && vista.contenido.buscable {
                    vista.enfocar_busqueda(window, cx);
                }
            }))
            .on_action(cx.listener(|vista, _: &Guardar, window, cx| vista.guardar(window, cx)))
            .on_action(cx.listener(|vista, _: &Cancelar, window, cx| vista.cancelar(window, cx)))
            .on_action(cx.listener(|vista, _: &Recargar, window, cx| {
                if vista.formulario.is_none() {
                    vista.recargar(window, cx);
                }
            }))
    }
}

#[cfg(test)]
mod pruebas;

#[cfg(test)]
mod tests {
    use super::{ColumnSort, orden_de};
    use crate::modulos::{Celda, fila};

    #[test]
    fn ordena_por_numero_o_texto_y_vuelve_al_orden_original() {
        let filas = vec![
            fila![1; "beta", 10_i64],
            fila![2; "Alfa", 9_i64],
            fila![3; "gama", Celda::con_orden("100,00", 100.0)],
        ];
        assert_eq!(orden_de(&filas, 0, ColumnSort::Ascending), [1, 0, 2]);
        assert_eq!(orden_de(&filas, 1, ColumnSort::Ascending), [1, 0, 2]);
        assert_eq!(orden_de(&filas, 1, ColumnSort::Descending), [2, 0, 1]);
        assert_eq!(orden_de(&filas, 1, ColumnSort::Default), [0, 1, 2]);
        assert_eq!(orden_de(&filas, 9, ColumnSort::Ascending), [0, 1, 2]);
    }
}
