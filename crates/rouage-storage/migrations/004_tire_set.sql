-- Pneus : la table prévue dès le départ reçoit le modèle, le code DOT, le démontage, la date de
-- mesure de l'usure, le prix et des notes.
ALTER TABLE tire_set ADD COLUMN model TEXT;
ALTER TABLE tire_set ADD COLUMN dot TEXT;
ALTER TABLE tire_set ADD COLUMN removed_date TEXT;
ALTER TABLE tire_set ADD COLUMN removed_km INTEGER;
ALTER TABLE tire_set ADD COLUMN tread_date TEXT;
ALTER TABLE tire_set ADD COLUMN price INTEGER;
ALTER TABLE tire_set ADD COLUMN notes TEXT;

CREATE INDEX idx_tire_set_vehicle ON tire_set(vehicle_id);
