//! Pantalla de inicio con el resumen de la carrera.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::prelude::*;
use gpui_kit::*;
use mifutbol_core::domain::display_datetime;
use mifutbol_core::domain::inicio::PartidoBreve;
use mifutbol_core::domain::{Language, RachaTipo, Resultado};

use crate::app::AppView;
use crate::i18n::{tr, tr_fmt};
use crate::widgets;

fn result_key(resultado: Resultado) -> &'static str {
    match resultado {
        Resultado::Victoria => "result_win",
        Resultado::Empate => "result_draw",
        Resultado::Derrota => "result_loss",
        Resultado::NoAplica => "result_na",
    }
}

fn streak_key(tipo: RachaTipo) -> &'static str {
    match tipo {
        RachaTipo::Positiva => "home_streak_positive",
        RachaTipo::Negativa => "home_streak_negative",
        RachaTipo::Neutral => "home_streak_neutral",
    }
}

fn match_card(
    cx: &App,
    lang: Language,
    title_key: &'static str,
    partido: Option<PartidoBreve>,
) -> Div {
    let card = widgets::card(cx).child(widgets::title(cx, tr(lang, title_key)));
    match partido {
        None => card.child(widgets::muted(cx, tr(lang, "home_no_matches"))),
        Some(partido) => {
            let resultado = tr(lang, result_key(partido.resultado));
            let line = tr_fmt(
                lang,
                "home_match_line",
                &[
                    ("goles", &partido.goles.to_string()),
                    ("asistencias", &partido.asistencias.to_string()),
                    ("resultado", resultado),
                ],
            );
            card.child(div().text_sm().child(display_datetime(partido.fecha_hora)))
                .children((!partido.rival.trim().is_empty()).then(|| {
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(format!("vs {}", partido.rival)))
                }))
                .child(widgets::muted(cx, line))
        }
    }
}

pub fn render(app: &mut AppView, _window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let Some(main) = app.main.as_ref() else {
        return div().into_any_element();
    };
    let lang = main.settings.language;
    let username = main.username.clone();
    let home = main.home.clone();
    let home_error = main.home_error.clone();
    let db_version = main.db_version;
    let db_path = main.sesion.db_path.display().to_string();

    let refresh = Button::new("home-refresh")
        .label(tr(lang, "home_refresh"))
        .outline()
        .on_click(cx.listener(
            |this: &mut AppView, _: &ClickEvent, window: &mut Window, cx: &mut Context<AppView>| {
                this.refresh_summary(window, cx);
            },
        ));

    let header = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap_4()
        .child(
            v_flex()
                .gap_1()
                .child(widgets::title(
                    cx,
                    tr_fmt(lang, "home_greeting", &[("name", &username)]),
                ))
                .child(widgets::muted(cx, tr(lang, "home_subtitle"))),
        )
        .child(refresh);

    let error_section = match home_error {
        Some(message) => widgets::error_text(cx, message),
        None => div(),
    };

    let mut body = v_flex().w_full().gap_4();
    if let Some(home) = home {
        let record = format!(
            "{} / {} / {}",
            home.mes.victorias, home.mes.empates, home.mes.derrotas
        );
        let performance = format!("{:.1}", home.mes.rendimiento_promedio);
        let month_card = widgets::card(cx)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(widgets::title(cx, tr(lang, "home_month")))
                    .child(widgets::muted(cx, home.mes.mes.clone())),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_6()
                    .child(widgets::stat(
                        cx,
                        tr(lang, "home_matches"),
                        home.mes.partidos.to_string(),
                    ))
                    .child(widgets::stat(
                        cx,
                        tr(lang, "home_goals"),
                        home.mes.goles.to_string(),
                    ))
                    .child(widgets::stat(
                        cx,
                        tr(lang, "home_assists"),
                        home.mes.asistencias.to_string(),
                    ))
                    .child(widgets::stat(cx, tr(lang, "home_record"), record))
                    .child(widgets::stat(cx, tr(lang, "home_performance"), performance)),
            );

        let streak_count = tr_fmt(
            lang,
            "home_streak_count",
            &[("count", &home.racha.cantidad.to_string())],
        );
        let streak_card = widgets::card(cx)
            .child(widgets::title(cx, tr(lang, "home_streak")))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(lang, streak_key(home.racha.tipo))),
            )
            .child(widgets::muted(cx, streak_count));

        let injuries_card = widgets::card(cx)
            .child(widgets::title(cx, tr(lang, "home_injuries")))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(home.lesiones_activas.to_string())),
            );

        let budget_card = widgets::card(cx)
            .child(widgets::title(cx, tr(lang, "home_budget")))
            .child(match home.presupuesto_alerta {
                Some(alerta) => div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(SharedString::from(alerta)),
                None => widgets::muted(cx, tr(lang, "home_budget_ok")),
            });

        let next_card = match_card(cx, lang, "home_next_match", home.proximo);
        let last_card = match_card(cx, lang, "home_last_match", home.ultimo);
        let achievement_card = match home.logro_cercano {
            Some(logro) => widgets::card(cx)
                .child(widgets::title(cx, tr(lang, "home_achievement")))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(logro.def.nombre.clone())),
                )
                .child(widgets::muted(cx, logro.texto_progreso())),
            None => widgets::card(cx)
                .child(widgets::title(cx, tr(lang, "home_achievement")))
                .child(widgets::muted(cx, tr(lang, "home_no_achievement"))),
        };

        body = body
            .child(month_card)
            .child(
                h_flex()
                    .w_full()
                    .items_stretch()
                    .flex_wrap()
                    .gap_4()
                    .child(streak_card)
                    .child(injuries_card)
                    .child(budget_card),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_stretch()
                    .flex_wrap()
                    .gap_4()
                    .child(next_card)
                    .child(last_card),
            )
            .child(achievement_card);

        let version_text = tr_fmt(
            lang,
            "home_version",
            &[("version", &db_version.to_string())],
        );
        body = body.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_4()
                .child(widgets::caption(
                    cx,
                    SharedString::from(format!("{}: {version_text}", tr(lang, "home_schema"))),
                ))
                .child(widgets::caption(
                    cx,
                    SharedString::from(format!("{}: {db_path}", tr(lang, "home_database"))),
                )),
        );
    }

    v_flex()
        .size_full()
        .p_8()
        .gap_5()
        .child(header)
        .child(error_section)
        .child(body)
        .into_any_element()
}
