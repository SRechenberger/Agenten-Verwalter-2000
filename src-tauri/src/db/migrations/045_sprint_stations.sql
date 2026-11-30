-- Sprint-Station (ADR 084, Abschnitt „Sprint-Stationen“): Name, Repositories (JSON-Liste aus Pfaden oder
-- Namen bekannter Repositories), Gruppe (Name) und Priorität des Vorhabens, das die Station anlegt, dazu
-- die Bindung an das angelegte Vorhaben und seinen Master. Die Bindung geht nicht über `session_id`: Der
-- Master des Kind-Vorhabens ist keine Station (S6, D9 greifen an ihm nicht).
ALTER TABLE implementation_stations ADD COLUMN project_name TEXT;
ALTER TABLE implementation_stations ADD COLUMN project_repositories TEXT;
ALTER TABLE implementation_stations ADD COLUMN project_group TEXT;
ALTER TABLE implementation_stations ADD COLUMN project_priority TEXT;
ALTER TABLE implementation_stations ADD COLUMN child_project_id TEXT;
ALTER TABLE implementation_stations ADD COLUMN child_master_session_id TEXT;
CREATE INDEX implementation_stations_child_master ON implementation_stations(child_master_session_id);
