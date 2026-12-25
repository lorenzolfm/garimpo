DROP TRIGGER sentinel_findings_active_since ON sentinel_findings;
DROP FUNCTION sentinel_findings_active_since();

ALTER TABLE sentinel_findings
  DROP CONSTRAINT sentinel_findings_active_since_finite,
  DROP COLUMN active_since;

DROP TABLE inbox_regrades;
DROP TYPE inbox_grade;
