ALTER TABLE links ADD COLUMN ticket TEXT;
ALTER TABLE links ADD COLUMN proof TEXT;
CREATE UNIQUE INDEX links_ticket ON links(ticket);
