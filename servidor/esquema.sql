-- Un resultado por prueba o directo. `owner` es la huella de una clave al azar que solo tiene cada app:
-- sirve para borrar lo propio y para que cada equipo cuente una vez. No hay nombres, canales ni direcciones IP.
CREATE TABLE IF NOT EXISTS results (
  owner TEXT NOT NULL,
  rid TEXT NOT NULL,
  day TEXT NOT NULL,
  combo TEXT NOT NULL,
  game TEXT NOT NULL,
  gpu TEXT NOT NULL,
  vram_gb INTEGER,
  cpu TEXT,
  ram_gb INTEGER,
  headset TEXT,
  vr INTEGER NOT NULL,
  height INTEGER NOT NULL,
  fps INTEGER NOT NULL,
  family TEXT NOT NULL,
  preset TEXT,
  bitrate INTEGER,
  vertical INTEGER NOT NULL,
  quality TEXT,
  game_fps REAL,
  game_low REAL,
  lag REAL NOT NULL,
  skipped REAL NOT NULL,
  vram_pct REAL,
  gpu_pct REAL,
  minutes INTEGER NOT NULL,
  stable INTEGER NOT NULL,
  PRIMARY KEY (owner, rid)
);
CREATE INDEX IF NOT EXISTS results_combo ON results (combo);
-- El último resumen, ya calculado. Leerlo cuesta una sola fila.
CREATE TABLE IF NOT EXISTS summary (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
