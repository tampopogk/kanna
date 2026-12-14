import { random } from "./bytes.ts";
import { type Identity, Refused } from "./identity.ts";
import { parse, type Proof, type Removal } from "./proofs.ts";

export const KINDS = ["mac", "linux", "phone"] as const;
export type Kind = (typeof KINDS)[number];
export const APP_DAYS = 30;

export type NewDevice = { key: string; name: string; kind: Kind };

export type Device = {
	key: string;
	name: string;
	kind: Kind;
	approved_by: string;
	since: number;
	last_seen: number | null;
	relay: string | null;
	addrs: string[];
	proof: Proof | null;
};

export function newDevice(body: unknown, key: string): NewDevice {
	const given = (body ?? {}) as { key?: unknown; name?: unknown; kind?: unknown };
	if (given.key !== key) {
		throw new Refused(400, "bad_request", "the body's key isn't the key that signed it");
	}
	const name = typeof given.name === "string" ? given.name.trim() : "";
	if (!name || name.length > 80) {
		throw new Refused(400, "bad_request", "a device needs a name of at most 80 characters");
	}
	if (!KINDS.includes(given.kind as Kind)) {
		throw new Refused(400, "bad_request", "a device's kind is mac, linux or phone");
	}
	return { key, name, kind: given.kind as Kind };
}

export function label(identity: Pick<Identity, "provider" | "subject">): string {
	return `${identity.provider}:${identity.subject}`;
}

export async function accountOf(db: D1Database, key: string): Promise<string | null> {
	const row = await db
		.prepare("SELECT account FROM devices WHERE key = ?")
		.bind(key)
		.first<{ account: string }>();
	return row?.account ?? null;
}

export async function join(
	db: D1Database,
	identity: Identity,
	device: NewDevice,
	now: number,
	proof: Proof | null = null,
): Promise<string> {
	const found = await db
		.prepare("SELECT account FROM identities WHERE provider = ? AND subject = ?")
		.bind(identity.provider, identity.subject)
		.first<{ account: string }>();
	const current = await accountOf(db, device.key);
	const account = found?.account ?? `acct-${random(8)}`;
	if (current && current !== account) {
		throw new Refused(
			409,
			"other_account",
			"this device is on another Kanna Cloud account: leave it first",
		);
	}
	const statements: D1PreparedStatement[] = [];
	if (!found) {
		statements.push(db.prepare("INSERT INTO accounts (id, made) VALUES (?, ?)").bind(account, now));
		statements.push(
			db
				.prepare("INSERT INTO identities (provider, subject, account, email) VALUES (?, ?, ?, ?)")
				.bind(identity.provider, identity.subject, account, identity.email),
		);
	} else if (identity.email) {
		statements.push(
			db
				.prepare("UPDATE identities SET email = ? WHERE provider = ? AND subject = ?")
				.bind(identity.email, identity.provider, identity.subject),
		);
	}
	statements.push(
		db
			.prepare(
				"INSERT INTO devices (key, account, name, kind, approved_by, since, proof) VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(key) DO UPDATE SET name = excluded.name, kind = excluded.kind, proof = excluded.proof, since = excluded.since",
			)
			.bind(
				device.key,
				account,
				device.name,
				device.kind,
				label(identity),
				now,
				proof && JSON.stringify(proof),
			),
	);
	await db.batch(statements);
	return account;
}

type DeviceRow = Omit<Device, "addrs" | "proof"> & { addrs: string | null; proof: string | null };

function device(row: DeviceRow): Device {
	return {
		...row,
		addrs: row.addrs ? (JSON.parse(row.addrs) as string[]) : [],
		proof: parse(row.proof),
	};
}

export async function devices(db: D1Database, account: string): Promise<Device[]> {
	const rows = await db
		.prepare(
			"SELECT key, name, kind, approved_by, since, last_seen, relay, addrs, proof FROM devices WHERE account = ? ORDER BY since",
		)
		.bind(account)
		.all<DeviceRow>();
	return rows.results.map(device);
}

export async function identities(db: D1Database, account: string): Promise<string[]> {
	const rows = await db
		.prepare("SELECT provider, subject FROM identities WHERE account = ? ORDER BY provider")
		.bind(account)
		.all<{ provider: Identity["provider"]; subject: string }>();
	return rows.results.map(label);
}

export type Where = { relay: string | null; addrs: string[]; apps: string[] };

export function where(body: unknown): Where {
	const given = (body ?? {}) as { relay?: unknown; addrs?: unknown; apps?: unknown };
	const strings = (value: unknown, max: number, what: string): string[] => {
		if (value === undefined || value === null) {
			return [];
		}
		if (
			!Array.isArray(value) ||
			value.length > max ||
			!value.every((v) => typeof v === "string" && v.length <= 200)
		) {
			throw new Refused(400, "bad_request", `${what} is a list of at most ${max} strings`);
		}
		return value as string[];
	};
	if (given.relay !== undefined && given.relay !== null && typeof given.relay !== "string") {
		throw new Refused(400, "bad_request", "relay is an https URL");
	}
	const relay = typeof given.relay === "string" ? given.relay : null;
	if (relay !== null && (relay.length > 200 || !relay.startsWith("https://"))) {
		throw new Refused(400, "bad_request", "relay is an https URL");
	}
	const apps = strings(given.apps, 64, "apps");
	if (!apps.every((k) => /^[0-9a-f]{64}$/.test(k))) {
		throw new Refused(400, "bad_request", "an app key is 64 hex digits");
	}
	return { relay, addrs: strings(given.addrs, 32, "addrs"), apps };
}

export async function report(db: D1Database, key: string, at: Where, now: number): Promise<void> {
	const statements = [
		db
			.prepare("UPDATE devices SET last_seen = ?, relay = ?, addrs = ? WHERE key = ?")
			.bind(now, at.relay, JSON.stringify(at.addrs), key),
	];
	for (const app of at.apps) {
		statements.push(
			db
				.prepare(
					"INSERT INTO apps (key, device, seen) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET seen = excluded.seen WHERE apps.device = excluded.device",
				)
				.bind(app, key, now),
		);
	}
	await db.batch(statements);
}

export async function remove(
	db: D1Database,
	account: string,
	key: string,
	signed: Removal | null,
	now: number,
): Promise<boolean> {
	const owner = await accountOf(db, key);
	if (owner !== account) {
		return false;
	}
	const statements = [
		db.prepare("DELETE FROM apps WHERE device = ?").bind(key),
		db.prepare("DELETE FROM devices WHERE key = ?").bind(key),
	];
	if (signed) {
		statements.push(
			db
				.prepare(
					"INSERT INTO removals (account, key, until, removal, made) VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
				)
				.bind(account, key, signed.body.until, JSON.stringify(signed), now),
		);
	}
	await db.batch(statements);
	return true;
}

export async function removals(db: D1Database, account: string): Promise<Removal[]> {
	const rows = await db
		.prepare("SELECT removal FROM removals WHERE account = ? ORDER BY made")
		.bind(account)
		.all<{ removal: string }>();
	return rows.results.map((r) => JSON.parse(r.removal) as Removal);
}

export async function admitted(db: D1Database, key: string, now: number): Promise<boolean> {
	const row = await db
		.prepare(
			"SELECT 1 AS ok FROM devices WHERE key = ?1 UNION ALL SELECT 1 AS ok FROM apps WHERE key = ?1 AND seen > ?2 LIMIT 1",
		)
		.bind(key, now - APP_DAYS * 86400)
		.first<{ ok: number }>();
	return row !== null;
}
