CREATE TABLE accounts (
	id TEXT PRIMARY KEY,
	made INTEGER NOT NULL
);

CREATE TABLE identities (
	provider TEXT NOT NULL,
	subject TEXT NOT NULL,
	account TEXT NOT NULL REFERENCES accounts(id),
	email TEXT,
	PRIMARY KEY (provider, subject)
);
CREATE INDEX identities_account ON identities(account);

CREATE TABLE devices (
	key TEXT PRIMARY KEY,
	account TEXT NOT NULL REFERENCES accounts(id),
	name TEXT NOT NULL,
	kind TEXT NOT NULL,
	approved_by TEXT NOT NULL,
	since INTEGER NOT NULL,
	last_seen INTEGER,
	relay TEXT,
	addrs TEXT
);
CREATE INDEX devices_account ON devices(account);

CREATE TABLE apps (
	key TEXT PRIMARY KEY,
	device TEXT NOT NULL REFERENCES devices(key) ON DELETE CASCADE,
	seen INTEGER NOT NULL
);
CREATE INDEX apps_device ON apps(device);

CREATE TABLE links (
	code TEXT PRIMARY KEY,
	state TEXT NOT NULL UNIQUE,
	key TEXT NOT NULL,
	name TEXT NOT NULL,
	kind TEXT NOT NULL,
	place TEXT,
	made INTEGER NOT NULL,
	expires INTEGER NOT NULL,
	signed_in TEXT,
	account TEXT
);
CREATE INDEX links_key ON links(key);

CREATE TABLE seen_signatures (
	hash TEXT PRIMARY KEY,
	expires INTEGER NOT NULL
);
CREATE INDEX seen_signatures_expires ON seen_signatures(expires);
