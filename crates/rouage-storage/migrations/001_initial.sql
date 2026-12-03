-- Schéma initial du fichier .rouage. Montants en centimes, dates ISO 8601.

CREATE TABLE attachment (
    id          INTEGER PRIMARY KEY,
    file_name   TEXT NOT NULL,
    mime_type   TEXT NOT NULL,
    sha256      TEXT NOT NULL UNIQUE,
    size_bytes  INTEGER NOT NULL,
    data        BLOB NOT NULL,          -- octets d'origine, intacts
    thumbnail   BLOB,                   -- JPEG réduit pour l'affichage
    added_at    TEXT NOT NULL
);

CREATE TABLE vehicle (
    id              INTEGER PRIMARY KEY,
    kind            TEXT NOT NULL CHECK (kind IN ('car','motorcycle','van','truck','bus','trailer','other')),
    name            TEXT NOT NULL,
    make            TEXT,
    model           TEXT,
    plate           TEXT,
    vin             TEXT,
    energy          TEXT,
    distance_unit   TEXT NOT NULL DEFAULT 'km' CHECK (distance_unit IN ('km','mi')),
    purchase_date   TEXT,
    purchase_price  INTEGER,
    purchase_km     INTEGER,
    main_photo_id   INTEGER REFERENCES attachment(id) ON DELETE SET NULL,
    archived        INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL
);

CREATE TABLE vehicle_photo (
    id            INTEGER PRIMARY KEY,
    vehicle_id    INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    attachment_id INTEGER NOT NULL REFERENCES attachment(id),
    caption       TEXT,
    position      INTEGER NOT NULL DEFAULT 0
);

-- Carte grise : rubriques européennes du certificat d'immatriculation.
CREATE TABLE registration_card (
    id              INTEGER PRIMARY KEY,
    vehicle_id      INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    scan_id         INTEGER REFERENCES attachment(id),   -- original conservé
    a_plate TEXT, b_first_registration TEXT, c1_holder TEXT, c4a_owner_mention TEXT,
    d1_make TEXT, d2_type TEXT, d21_cnit TEXT, d3_model TEXT, e_vin TEXT,
    f1_max_mass INTEGER, f2_max_mass_national INTEGER, f3_max_train_mass INTEGER,
    g_mass_in_service INTEGER, g1_empty_mass INTEGER, h_validity TEXT, i_issue_date TEXT,
    j_category TEXT, j1_genre TEXT, j2_body TEXT, j3_body_national TEXT, k_type_approval TEXT,
    p1_displacement TEXT, p2_power_kw TEXT, p3_energy TEXT, p6_fiscal_hp INTEGER,
    q_power_mass_ratio TEXT, s1_seats INTEGER, s2_standing INTEGER,
    u1_noise_db TEXT, u2_engine_rpm TEXT, v7_co2 TEXT, v9_env_class TEXT,
    x1_next_inspection TEXT, y1_y6_taxes TEXT, z_mentions TEXT,
    ocr_confidence  TEXT,          -- JSON { "a_plate": 0.98, ... }
    validated_at    TEXT
);

CREATE TABLE provider (
    id      INTEGER PRIMARY KEY,
    kind    TEXT NOT NULL CHECK (kind IN ('garage','insurer','inspection_center','other')),
    name    TEXT NOT NULL,
    address TEXT, phone TEXT, email TEXT, notes TEXT
);

CREATE TABLE odometer_reading (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    km          INTEGER NOT NULL,
    source      TEXT NOT NULL CHECK (source IN ('maintenance','fuel','inspection','manual'))
);

CREATE TABLE maintenance (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    km          INTEGER,
    provider_id INTEGER REFERENCES provider(id) ON DELETE SET NULL,
    kind        TEXT NOT NULL,
    total_price INTEGER,
    invoice_id  INTEGER REFERENCES attachment(id),
    notes       TEXT
);

CREATE TABLE maintenance_item (
    id             INTEGER PRIMARY KEY,
    maintenance_id INTEGER NOT NULL REFERENCES maintenance(id) ON DELETE CASCADE,
    category       TEXT NOT NULL,   -- oil_change, filter, brakes, tires, timing_belt...
    part           TEXT,
    quantity       REAL,
    price          INTEGER
);

CREATE TABLE inspection (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    km          INTEGER,
    provider_id INTEGER REFERENCES provider(id) ON DELETE SET NULL,
    result      TEXT NOT NULL CHECK (result IN ('pass','recheck','fail')),
    defects     TEXT,
    next_due    TEXT,
    report_id   INTEGER REFERENCES attachment(id),
    price       INTEGER
);

CREATE TABLE reminder_rule (
    id            INTEGER PRIMARY KEY,
    vehicle_id    INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    category      TEXT NOT NULL,
    label         TEXT,
    interval_days INTEGER,
    interval_km   INTEGER,
    warn_days     INTEGER NOT NULL DEFAULT 30,
    warn_km       INTEGER NOT NULL DEFAULT 1000,
    active        INTEGER NOT NULL DEFAULT 1,
    CHECK (interval_days IS NOT NULL OR interval_km IS NOT NULL)
);

CREATE TABLE fuel_entry (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    km          INTEGER NOT NULL,
    quantity    REAL NOT NULL,             -- litres ou kWh
    unit        TEXT NOT NULL DEFAULT 'l' CHECK (unit IN ('l','kwh')),
    price       INTEGER,
    full_tank   INTEGER NOT NULL DEFAULT 1,
    station     TEXT
);

CREATE TABLE insurance_policy (
    id            INTEGER PRIMARY KEY,
    vehicle_id    INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    provider_id   INTEGER REFERENCES provider(id) ON DELETE SET NULL,
    contract_no   TEXT,
    coverage      TEXT,
    start_date    TEXT NOT NULL,
    end_date      TEXT,
    premium       INTEGER,
    deductible    INTEGER,
    certificate_id INTEGER REFERENCES attachment(id)
);

CREATE TABLE fine (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    place       TEXT,
    reason      TEXT,
    amount      INTEGER,
    points      INTEGER,
    driver      TEXT,
    status      TEXT NOT NULL DEFAULT 'to_pay' CHECK (status IN ('to_pay','paid','contested')),
    pay_before  TEXT,
    notice_id   INTEGER REFERENCES attachment(id)
);

CREATE TABLE expense (
    id          INTEGER PRIMARY KEY,
    vehicle_id  INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    date        TEXT NOT NULL,
    category    TEXT NOT NULL,   -- toll, parking, wash, tax...
    amount      INTEGER NOT NULL,
    notes       TEXT,
    receipt_id  INTEGER REFERENCES attachment(id)
);

CREATE TABLE tire_set (
    id            INTEGER PRIMARY KEY,
    vehicle_id    INTEGER NOT NULL REFERENCES vehicle(id) ON DELETE CASCADE,
    size          TEXT,
    brand         TEXT,
    season        TEXT CHECK (season IN ('summer','winter','all_season')),
    mounted_date  TEXT,
    mounted_km    INTEGER,
    tread_mm      REAL
);

CREATE TABLE setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE INDEX idx_odometer_vehicle ON odometer_reading(vehicle_id, date);
CREATE INDEX idx_maintenance_vehicle ON maintenance(vehicle_id, date);
CREATE INDEX idx_inspection_vehicle ON inspection(vehicle_id, date);
CREATE INDEX idx_fuel_vehicle ON fuel_entry(vehicle_id, date);

INSERT INTO setting(key, value) VALUES ('language', 'fr'), ('currency', 'EUR');
