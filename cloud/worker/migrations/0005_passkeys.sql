ALTER TABLE accounts ADD COLUMN handle TEXT;
CREATE UNIQUE INDEX accounts_handle ON accounts(handle);
ALTER TABLE devices ADD COLUMN proof TEXT;

CREATE TABLE passkeys (
	credential TEXT PRIMARY KEY,
	account TEXT NOT NULL REFERENCES accounts(id),
	public_key TEXT NOT NULL,
	alg INTEGER NOT NULL,
	name TEXT NOT NULL,
	added_by TEXT,
	added INTEGER NOT NULL,
	statement TEXT,
	removed INTEGER,
	removed_by TEXT,
	removed_statement TEXT
);
CREATE INDEX passkeys_account ON passkeys(account);

CREATE TABLE passkey_challenges (
	r TEXT PRIMARY KEY,
	key TEXT NOT NULL,
	purpose TEXT NOT NULL,
	account TEXT,
	handle TEXT,
	expires INTEGER NOT NULL
);
CREATE INDEX passkey_challenges_key ON passkey_challenges(key);
