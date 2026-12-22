//! Muestras de `MiFutbolServidor/fixtures`: lo que baja del servidor se guarda y
//! vuelve a subir igual. Si el contrato cambia allá, se copian de nuevo acá.

use mifutbol_core::db::Database;
use mifutbol_core::db::sync_repo::{Entidad, aplicar_pagina, registro_local};
use serde_json::Value;

fn aplicar(db: &mut Database, entidad: Entidad, muestra: &str) -> (Value, Option<Value>) {
    let registro: Value = serde_json::from_str(muestra).unwrap();
    aplicar_pagina(db.conn_mut(), entidad, std::slice::from_ref(&registro)).unwrap();
    let uuid = registro["uuid"].as_str().unwrap();
    let local = registro_local(db.conn(), entidad, uuid).unwrap();
    (registro, local)
}

#[test]
fn las_muestras_del_servidor_van_y_vuelven() {
    let mut db = Database::open_in_memory().unwrap();
    for (nombre, entidad, muestra) in [
        (
            "cancha",
            Entidad::Cancha,
            include_str!("fixtures_sync/cancha.json"),
        ),
        (
            "camiseta",
            Entidad::Camiseta,
            include_str!("fixtures_sync/camiseta.json"),
        ),
        (
            "botin",
            Entidad::Botin,
            include_str!("fixtures_sync/botin.json"),
        ),
        (
            "partido",
            Entidad::Partido,
            include_str!("fixtures_sync/partido.json"),
        ),
        (
            "partido_min",
            Entidad::Partido,
            include_str!("fixtures_sync/partido_min.json"),
        ),
        (
            "partido_claves_extra",
            Entidad::Partido,
            include_str!("fixtures_sync/partido_claves_extra.json"),
        ),
    ] {
        let (remoto, local) = aplicar(&mut db, entidad, muestra);
        let local = local.unwrap_or_else(|| panic!("{nombre} no se guardó"));
        for (clave, valor) in remoto["payload"].as_object().unwrap() {
            assert_eq!(&local["payload"][clave], valor, "{nombre}.{clave}");
        }
    }

    let (_, local) = aplicar(
        &mut db,
        Entidad::Partido,
        include_str!("fixtures_sync/partido_lapida.json"),
    );
    assert!(
        local.is_none_or(|registro| registro["deleted"] == true),
        "la lápida borra el partido"
    );
    let quedan: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM partido", [], |row| row.get(0))
        .unwrap();
    assert_eq!(quedan, 2);
}
