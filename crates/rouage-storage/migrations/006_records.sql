-- Fiches simples : travaux à prévoir, documents, trajets, états des lieux, sinistres,
-- conducteurs, pièces. Colonnes décrites dans rouage-core/src/record.rs.

CREATE TABLE planned_work (
    id INTEGER PRIMARY KEY,
    vehicle_id INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'todo',
    priority TEXT NOT NULL DEFAULT 'normal',
    date TEXT, km INTEGER, garage TEXT, estimate INTEGER, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE document (
    id INTEGER PRIMARY KEY,
    vehicle_id INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'other',
    date TEXT, end_date TEXT, warn_days INTEGER, reference TEXT, amount INTEGER, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE trip (
    id INTEGER PRIMARY KEY,
    vehicle_id INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'business',
    driver TEXT, purpose TEXT, departure TEXT, arrival TEXT,
    start_km INTEGER, end_km INTEGER, distance INTEGER, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE handover (
    id INTEGER PRIMARY KEY,
    vehicle_id INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date TEXT NOT NULL,
    direction TEXT NOT NULL DEFAULT 'out',
    driver TEXT NOT NULL,
    km INTEGER, fuel TEXT, condition TEXT, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE claim (
    id INTEGER PRIMARY KEY,
    vehicle_id INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'accident',
    status TEXT NOT NULL DEFAULT 'open',
    driver TEXT, place TEXT, third_party TEXT, reference TEXT,
    cost INTEGER, refund INTEGER, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE driver (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    phone TEXT, email TEXT, licence_number TEXT, licence_end TEXT, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE part (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    reference TEXT, brand TEXT, quantity INTEGER, min_quantity INTEGER, price INTEGER,
    location TEXT, fits TEXT, notes TEXT,
    file_id INTEGER REFERENCES attachment(id)
);

CREATE INDEX idx_planned_work_vehicle ON planned_work(vehicle_id);
CREATE INDEX idx_document_vehicle ON document(vehicle_id);
CREATE INDEX idx_trip_vehicle ON trip(vehicle_id, date);
CREATE INDEX idx_handover_vehicle ON handover(vehicle_id, date);
CREATE INDEX idx_claim_vehicle ON claim(vehicle_id, date);

-- Relevé créé par un trajet ou un état des lieux : il suit sa fiche.
ALTER TABLE odometer_reading ADD COLUMN trip_id INTEGER REFERENCES trip(id) ON DELETE CASCADE;
ALTER TABLE odometer_reading ADD COLUMN handover_id INTEGER REFERENCES handover(id) ON DELETE CASCADE;

-- Coût total réel : loyer ou crédit, revente et budget.
ALTER TABLE vehicle ADD COLUMN monthly_payment INTEGER;
ALTER TABLE vehicle ADD COLUMN estimated_value INTEGER;
ALTER TABLE vehicle ADD COLUMN sale_date TEXT;
ALTER TABLE vehicle ADD COLUMN sale_price INTEGER;
ALTER TABLE vehicle ADD COLUMN yearly_budget INTEGER;
