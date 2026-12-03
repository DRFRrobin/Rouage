-- Date de première mise en circulation (rubrique B de la carte grise) : base du premier contrôle
-- technique. Relevés de compteur créés par un contrôle technique ou un plein, supprimés avec lui.
ALTER TABLE vehicle ADD COLUMN first_registration TEXT;

ALTER TABLE odometer_reading
    ADD COLUMN inspection_id INTEGER REFERENCES inspection(id) ON DELETE CASCADE;
ALTER TABLE odometer_reading
    ADD COLUMN fuel_id INTEGER REFERENCES fuel_entry(id) ON DELETE CASCADE;

CREATE INDEX idx_odometer_inspection ON odometer_reading(inspection_id);
CREATE INDEX idx_odometer_fuel ON odometer_reading(fuel_id);
