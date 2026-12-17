ALTER TABLE templates ADD COLUMN clinic_id TEXT REFERENCES clinics(id);
UPDATE templates SET clinic_id = owner_id WHERE owner_type = 'clinic' AND owner_id IN (SELECT id FROM clinics);
WITH evidence AS (
  SELECT v.template_id, p.clinic_id FROM template_versions v
  JOIN prescriptions p ON p.template_version_id = v.id
  UNION
  SELECT v.template_id, a.clinic_id FROM template_versions v
  JOIN template_version_assets va ON va.template_version_id = v.id
  JOIN assets a ON a.id = va.asset_id
), origins AS (
  SELECT template_id, CASE WHEN count(*) = 1 THEN min(clinic_id) END AS clinic_id
  FROM evidence GROUP BY template_id
  UNION ALL
  SELECT t.id, min(m.clinic_id) FROM templates t
  JOIN doctors d ON d.id = t.owner_id
  JOIN clinic_members m ON m.profile_id = d.profile_id
  WHERE t.owner_type = 'doctor' AND NOT EXISTS (SELECT 1 FROM evidence e WHERE e.template_id = t.id)
  GROUP BY t.id HAVING count(*) = 1
)
UPDATE templates SET clinic_id = (SELECT o.clinic_id FROM origins o WHERE o.template_id = templates.id)
WHERE owner_type = 'doctor';

CREATE TRIGGER clinic_template_origin AFTER INSERT ON templates
WHEN NEW.clinic_id IS NULL AND NEW.owner_type = 'clinic'
BEGIN
  UPDATE templates SET clinic_id = NEW.owner_id WHERE id = NEW.id;
END;

CREATE TABLE audit_practices (
  audit_id TEXT PRIMARY KEY REFERENCES audit_log(id),
  clinic_id TEXT NOT NULL
);
CREATE INDEX idx_audit_practices_clinic ON audit_practices(clinic_id, audit_id);

CREATE VIEW audit_origin AS
SELECT a.id AS audit_id, CASE a.entity
  WHEN 'clinic' THEN a.entity_id
  WHEN 'patient' THEN COALESCE((SELECT clinic_id FROM patients WHERE id = a.entity_id),
    (SELECT id FROM clinics WHERE id = a.entity_id))
  WHEN 'prescription' THEN COALESCE((SELECT clinic_id FROM prescriptions WHERE id = a.entity_id),
    json_extract(a.metadata_json, '$.clinic_id'))
  WHEN 'prescription_item' THEN (SELECT clinic_id FROM prescriptions WHERE id = json_extract(a.metadata_json, '$.prescription_id'))
  WHEN 'template' THEN (SELECT clinic_id FROM templates WHERE id = a.entity_id)
  WHEN 'template_version' THEN (SELECT t.clinic_id FROM templates t JOIN template_versions v ON v.template_id = t.id WHERE v.id = a.entity_id)
  WHEN 'asset' THEN (SELECT clinic_id FROM assets WHERE id = a.entity_id)
  WHEN 'verification' THEN (SELECT p.clinic_id FROM prescriptions p JOIN verification_codes v ON v.prescription_id = p.id WHERE v.id = a.entity_id)
  ELSE COALESCE(json_extract(a.metadata_json, '$.clinic_id'),
    (SELECT min(clinic_id) FROM clinic_members WHERE profile_id = a.actor_id HAVING count(*) = 1))
END AS clinic_id FROM (
  SELECT id, actor_id, entity, entity_id,
         CASE WHEN json_valid(metadata_json) THEN metadata_json END AS metadata_json
  FROM audit_log
) a;

INSERT INTO audit_practices SELECT audit_id, clinic_id FROM audit_origin WHERE clinic_id IS NOT NULL;
CREATE TRIGGER audit_practice_insert AFTER INSERT ON audit_log
BEGIN
  INSERT INTO audit_practices SELECT audit_id, clinic_id FROM audit_origin
  WHERE audit_id = NEW.id AND clinic_id IS NOT NULL;
END;
