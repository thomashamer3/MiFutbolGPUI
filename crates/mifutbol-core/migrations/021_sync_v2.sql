-- 021_sync_v2.sql — Contrato de sincronización v2 (MiFutbolServidor/CONTRATO_SYNC.md).
-- Las 4 entidades (cancha, camiseta, botín y partido) viajan con uuid, marca UTC
-- `YYYY-MM-DDTHH:MM:SS.sssZ`, `sync_base` (última versión acordada con el
-- servidor) y `sync_payload` (último payload, para preservar claves desconocidas).
--
-- Marca de tiempo: `updated_at` sigue siendo la hora local que usa el resto de la
-- app. La marca que viaja es la de `sync_dirty.creado_en`, que escriben los
-- triggers al modificar la fila (UTC ms Z), y `actualizado_en` guarda la última
-- marca acordada con el servidor. Así los triggers nunca reescriben la fila y el
-- historial de Ctrl+Z no se ensucia.
--
-- Lo que escribe la sincronización (aplicar un cambio remoto, uuid nuevos) corre
-- con `sync_control.aplicando = 1`: los triggers no encolan nada (regla 9).

-- La migración no es una acción del usuario.
UPDATE undo_control SET suspendido = 1 WHERE id = 1;

-- Triggers v1: se reemplazan más abajo (la cola ahora es de las 4 entidades).
DROP TRIGGER IF EXISTS trg_partido_sync_insert;
DROP TRIGGER IF EXISTS trg_partido_sync_update;
DROP TRIGGER IF EXISTS trg_partido_sync_delete;
DROP TRIGGER IF EXISTS trg_camiseta_sync_delete;
DROP TRIGGER IF EXISTS trg_botin_sync_delete;

-- ---------------------------------------------------------------- Columnas
ALTER TABLE cancha ADD COLUMN uuid TEXT;
-- RPE 1–10 (0 = sin dato): MiFutbolC y Mobile lo tienen, R no.
ALTER TABLE partido ADD COLUMN esfuerzo_percibido INTEGER NOT NULL DEFAULT 0
    CHECK (esfuerzo_percibido BETWEEN 0 AND 10);

ALTER TABLE cancha   ADD COLUMN actualizado_en TEXT NOT NULL DEFAULT '';
ALTER TABLE camiseta ADD COLUMN actualizado_en TEXT NOT NULL DEFAULT '';
ALTER TABLE botin    ADD COLUMN actualizado_en TEXT NOT NULL DEFAULT '';
ALTER TABLE partido  ADD COLUMN actualizado_en TEXT NOT NULL DEFAULT '';
ALTER TABLE cancha   ADD COLUMN sync_base TEXT;
ALTER TABLE camiseta ADD COLUMN sync_base TEXT;
ALTER TABLE botin    ADD COLUMN sync_base TEXT;
ALTER TABLE partido  ADD COLUMN sync_base TEXT;
ALTER TABLE cancha   ADD COLUMN sync_payload TEXT;
ALTER TABLE camiseta ADD COLUMN sync_payload TEXT;
ALTER TABLE botin    ADD COLUMN sync_payload TEXT;
ALTER TABLE partido  ADD COLUMN sync_payload TEXT;

-- ------------------------------------------------------------ uuid únicos
UPDATE cancha SET uuid = lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', abs(random()) % 4 + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))
 WHERE uuid IS NULL OR TRIM(uuid) = '';
UPDATE camiseta SET uuid = lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', abs(random()) % 4 + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))
 WHERE uuid IS NULL OR TRIM(uuid) = '';
UPDATE botin SET uuid = lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', abs(random()) % 4 + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))
 WHERE uuid IS NULL OR TRIM(uuid) = '';
-- Partidos: también los uuid repetidos (en v1 el índice no era único).
UPDATE partido SET uuid = lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', abs(random()) % 4 + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6)))
 WHERE uuid IS NULL OR TRIM(uuid) = ''
    OR id NOT IN (SELECT MIN(id) FROM partido GROUP BY uuid);
DROP INDEX IF EXISTS idx_partido_uuid;
CREATE UNIQUE INDEX IF NOT EXISTS idx_partido_uuid ON partido(uuid);
CREATE UNIQUE INDEX IF NOT EXISTS idx_cancha_uuid ON cancha(uuid);

-- ------------------------------------- actualizado_en: hora local → UTC ms Z
UPDATE cancha SET actualizado_en = COALESCE(
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(updated_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(created_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
UPDATE camiseta SET actualizado_en = COALESCE(
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(updated_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(created_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
UPDATE botin SET actualizado_en = COALESCE(
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(updated_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
UPDATE partido SET actualizado_en = COALESCE(
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(updated_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(created_at, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

-- ------------------------------------------------------- Cola y conflictos
-- `partido_id` pasa a ser el id local de la fila de `entidad` (sirve para
-- completar el uuid de las filas que todavía no lo tienen).
ALTER TABLE sync_dirty ADD COLUMN entidad TEXT NOT NULL DEFAULT 'partido';
-- Lápida local: `sync_base` de la fila borrada (la fila ya no existe).
ALTER TABLE sync_dirty ADD COLUMN sync_base TEXT;
CREATE INDEX IF NOT EXISTS idx_sync_dirty_entidad ON sync_dirty(entidad, uuid);
-- `creado_en` es la marca del cambio que viaja: pasa a UTC ms Z.
UPDATE sync_dirty SET creado_en = COALESCE(
    strftime('%Y-%m-%dT%H:%M:%fZ', NULLIF(creado_en, ''), 'utc'),
    strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
-- Los conflictos v1 eran contra el servidor v1, que no se migra: el cambio
-- local vuelve a quedar pendiente para el servidor v2.
DELETE FROM sync_conflicto;
UPDATE sync_dirty SET estado = 'pendiente', ultimo_error = NULL WHERE estado = 'conflicto';
ALTER TABLE sync_conflicto ADD COLUMN entidad TEXT NOT NULL DEFAULT 'partido';

-- Las lápidas de camisetas y botines pasan a la cola (ya estaban en UTC ms Z).
INSERT INTO sync_dirty (entidad, uuid, operacion, estado, creado_en)
SELECT entidad, uuid, 'eliminar', 'pendiente', creado_en FROM sync_tombstones;
DROP TABLE IF EXISTS sync_tombstones;

-- El cursor v1 (por `updated_at_client`) no sirve: v2 usa uno por colección.
DELETE FROM sync_config WHERE clave = 'cursor';

CREATE TABLE IF NOT EXISTS sync_control (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    aplicando INTEGER NOT NULL DEFAULT 0 CHECK (aplicando IN (0,1))
);
INSERT OR IGNORE INTO sync_control (id, aplicando) VALUES (1, 0);

-- ------------------------------------------------------------- Triggers
CREATE TRIGGER IF NOT EXISTS trg_cancha_sync_ai AFTER INSERT ON cancha
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('cancha', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_cancha_sync_au AFTER UPDATE ON cancha
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('cancha', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_cancha_sync_ad AFTER DELETE ON cancha
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
 AND old.uuid IS NOT NULL AND TRIM(old.uuid) <> ''
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, sync_base, creado_en)
  VALUES ('cancha', old.id, old.uuid, 'eliminar', 'pendiente', old.sync_base, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER IF NOT EXISTS trg_camiseta_sync_ai AFTER INSERT ON camiseta
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('camiseta', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_camiseta_sync_au AFTER UPDATE ON camiseta
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('camiseta', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_camiseta_sync_ad AFTER DELETE ON camiseta
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
 AND old.uuid IS NOT NULL AND TRIM(old.uuid) <> ''
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, sync_base, creado_en)
  VALUES ('camiseta', old.id, old.uuid, 'eliminar', 'pendiente', old.sync_base, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER IF NOT EXISTS trg_botin_sync_ai AFTER INSERT ON botin
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('botin', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_botin_sync_au AFTER UPDATE ON botin
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('botin', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_botin_sync_ad AFTER DELETE ON botin
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
 AND old.uuid IS NOT NULL AND TRIM(old.uuid) <> ''
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, sync_base, creado_en)
  VALUES ('botin', old.id, old.uuid, 'eliminar', 'pendiente', old.sync_base, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER IF NOT EXISTS trg_partido_sync_ai AFTER INSERT ON partido
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('partido', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_partido_sync_au AFTER UPDATE ON partido
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  VALUES ('partido', new.id, new.uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
CREATE TRIGGER IF NOT EXISTS trg_partido_sync_ad AFTER DELETE ON partido
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
 AND old.uuid IS NOT NULL AND TRIM(old.uuid) <> ''
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, sync_base, creado_en)
  VALUES ('partido', old.id, old.uuid, 'eliminar', 'pendiente', old.sync_base, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- `favorito` viaja con el partido pero vive en `partido_meta`.
CREATE TRIGGER IF NOT EXISTS trg_partido_meta_sync_ai AFTER INSERT ON partido_meta
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  SELECT 'partido', id, uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM partido WHERE id = new.partido_id;
END;
CREATE TRIGGER IF NOT EXISTS trg_partido_meta_sync_au AFTER UPDATE ON partido_meta
WHEN (SELECT aplicando FROM sync_control WHERE id = 1) = 0
BEGIN
  INSERT INTO sync_dirty (entidad, partido_id, uuid, operacion, estado, creado_en)
  SELECT 'partido', id, uuid, 'upsert', 'pendiente', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM partido WHERE id = new.partido_id;
END;

UPDATE undo_control SET suspendido = 0 WHERE id = 1;
