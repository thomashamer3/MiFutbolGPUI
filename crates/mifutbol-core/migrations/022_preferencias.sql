-- Preferencias que MiFutbolC tiene y aquí faltaban.
-- acento: 0 = el del tema, 1 = azul, 2 = violeta, 3 = verde, 4 = amarillo (códigos de `estilo.h`).
ALTER TABLE settings ADD COLUMN acento INTEGER NOT NULL DEFAULT 0 CHECK (acento BETWEEN 0 AND 4);
-- Copia diaria al iniciar sesión: días que se conservan (0 = sin copia automática).
ALTER TABLE settings ADD COLUMN copias_dias INTEGER NOT NULL DEFAULT 7 CHECK (copias_dias BETWEEN 0 AND 365);
-- Reporte general automático: cada cuántos días se genera (0 = nunca).
ALTER TABLE settings ADD COLUMN reporte_dias INTEGER NOT NULL DEFAULT 0 CHECK (reporte_dias BETWEEN 0 AND 365);
