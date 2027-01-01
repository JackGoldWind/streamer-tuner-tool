-- De la base de datos de la 0.16 a la 0.28.3. Se ejecuta una vez, antes de desplegar el receptor nuevo.
ALTER TABLE plays ADD COLUMN public INTEGER NOT NULL DEFAULT 0;
ALTER TABLE plays ADD COLUMN settings TEXT;
