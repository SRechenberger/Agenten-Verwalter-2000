ALTER TABLE projects ADD COLUMN behavior TEXT;
ALTER TABLE agent_types ADD COLUMN behavior TEXT;
ALTER TABLE sessions ADD COLUMN behavior TEXT;
ALTER TABLE sessions ADD COLUMN system_prompt TEXT;
