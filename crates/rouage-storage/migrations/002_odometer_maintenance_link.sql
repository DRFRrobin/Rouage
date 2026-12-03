-- Relie un relevé de compteur à l'entretien qui l'a créé : modifier ou supprimer
-- l'entretien met à jour ou retire son relevé.
ALTER TABLE odometer_reading
    ADD COLUMN maintenance_id INTEGER REFERENCES maintenance(id) ON DELETE CASCADE;

CREATE INDEX idx_odometer_maintenance ON odometer_reading(maintenance_id);
CREATE INDEX idx_vehicle_photo_vehicle ON vehicle_photo(vehicle_id, position);
CREATE INDEX idx_maintenance_item_maintenance ON maintenance_item(maintenance_id);
