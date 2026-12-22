//! MiFutbolCore — dominio, persistencia y servicios de MiFutbol.
//!
//! Este crate no conoce ninguna biblioteca de interfaz: lo comparten la
//! aplicación GPUI, la TUI de MiFutbolR y las pruebas de caracterización.

pub mod auth;
pub mod config;
pub mod db;
pub mod domain;
pub mod i18n;
pub mod services;
pub mod util;
