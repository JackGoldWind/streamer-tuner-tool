-- De la base de datos de la 0.15 a la 0.16. Se ejecuta una vez.
ALTER TABLE results ADD COLUMN mods TEXT;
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
