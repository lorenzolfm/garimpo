CREATE TYPE project_mode AS ENUM (
  'gate',
  'shadow'
);

ALTER TABLE projects
  ADD COLUMN mode project_mode;

UPDATE projects
   SET mode = 'gate'
 WHERE mode IS NULL;
