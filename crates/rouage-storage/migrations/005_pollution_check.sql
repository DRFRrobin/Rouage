-- Contrôle complémentaire « pollution » des utilitaires légers, un an après chaque contrôle
-- technique. Rangé avec les contrôles techniques, mais sans effet sur leur échéance.
ALTER TABLE inspection ADD COLUMN pollution INTEGER NOT NULL DEFAULT 0;
