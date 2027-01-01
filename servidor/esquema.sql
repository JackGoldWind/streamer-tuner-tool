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
  mods TEXT,
  PRIMARY KEY (owner, rid)
);
CREATE INDEX IF NOT EXISTS results_combo ON results (combo);
-- Pruebas de solo jugar, desde la 0.16.
CREATE TABLE IF NOT EXISTS plays (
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
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  quality TEXT NOT NULL,
  upscale TEXT NOT NULL,
  framegen INTEGER NOT NULL,
  mods TEXT NOT NULL,
  game_fps REAL NOT NULL,
  game_low REAL,
  vram_pct REAL,
  gpu_pct REAL,
  minutes INTEGER NOT NULL,
  public INTEGER NOT NULL DEFAULT 0,
  settings TEXT,
  PRIMARY KEY (owner, rid)
);
CREATE INDEX IF NOT EXISTS plays_combo ON plays (combo);
-- Una opinión por equipo y combinación publicada. Sin texto: solo si funcionó.
CREATE TABLE IF NOT EXISTS votes (
  owner TEXT NOT NULL,
  kind TEXT NOT NULL,
  combo TEXT NOT NULL,
  ok INTEGER NOT NULL,
  day TEXT NOT NULL,
  PRIMARY KEY (owner, kind, combo)
);
CREATE INDEX IF NOT EXISTS votes_combo ON votes (kind, combo);
-- El último resumen, ya calculado. Leerlo cuesta una sola fila.
CREATE TABLE IF NOT EXISTS summary (id INTEGER PRIMARY KEY CHECK (id = 1), body TEXT NOT NULL);
