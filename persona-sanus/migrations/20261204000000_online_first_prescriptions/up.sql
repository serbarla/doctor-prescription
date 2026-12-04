ALTER TABLE prescriptions DROP COLUMN rx_block_id;
ALTER TABLE clinics DROP COLUMN rx_block_size;
DROP TABLE rx_blocks;
