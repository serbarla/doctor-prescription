CREATE TABLE rx_blocks (
  id           TEXT PRIMARY KEY,
  clinic_id    TEXT NOT NULL REFERENCES clinics(id) ON DELETE CASCADE,
  device_id    TEXT NOT NULL REFERENCES devices(id),
  start_number INTEGER NOT NULL,
  end_number   INTEGER NOT NULL,
  consumed     INTEGER NOT NULL DEFAULT 0 CHECK (consumed >= 0),
  status       TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','exhausted','revoked')),
  allocated_at TEXT NOT NULL,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  created_by   TEXT REFERENCES profiles(id),
  CHECK (start_number > 0 AND end_number >= start_number),
  CHECK (consumed <= end_number - start_number + 1),
  UNIQUE (clinic_id, start_number)
);
CREATE UNIQUE INDEX uq_rx_blocks_active ON rx_blocks (device_id) WHERE status = 'active';
ALTER TABLE prescriptions ADD COLUMN rx_block_id TEXT REFERENCES rx_blocks(id);
ALTER TABLE clinics ADD COLUMN rx_block_size INTEGER NOT NULL DEFAULT 50;
