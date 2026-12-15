ALTER TABLE devices ADD COLUMN proof TEXT;

CREATE TABLE removals (
	account TEXT NOT NULL REFERENCES accounts(id),
	key TEXT NOT NULL,
	until INTEGER NOT NULL,
	removal TEXT NOT NULL,
	made INTEGER NOT NULL,
	PRIMARY KEY (account, key, until)
);

CREATE TABLE test_keys (
	kid TEXT PRIMARY KEY,
	private TEXT NOT NULL,
	public TEXT NOT NULL
);
