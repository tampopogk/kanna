import type { Identity } from "./identity.ts";
import type { Kind, NewDevice } from "./accounts.ts";
import { random, sha256 } from "./bytes.ts";

export const ALPHABET = "BCDFGHJKLMNPQRSTVWXZ";
export const CODE_LETTERS = 8;
export const LINK_SECONDS = 600;

export function newCode(): string {
	const out: string[] = [];
	while (out.length < CODE_LETTERS) {
		for (const b of crypto.getRandomValues(new Uint8Array(16))) {
			if (b < 240 && out.length < CODE_LETTERS) {
				out.push(ALPHABET[b % 20]);
			}
		}
	}
	return `${out.slice(0, 4).join("")}-${out.slice(4).join("")}`;
}

export function normal(code: string): string | null {
	const letters = code.toUpperCase().replace(/[^A-Z]/g, "");
	if (letters.length !== CODE_LETTERS || !letters.split("").every((c) => ALPHABET.includes(c))) {
		return null;
	}
	return letters;
}

export type Link = {
	code: string;
	state: string;
	key: string;
	name: string;
	kind: Kind;
	place: string | null;
	made: number;
	expires: number;
	signed_in: string | null;
	account: string | null;
	browser: string | null;
	ticket: string | null;
	proof: string | null;
	callback: string | null;
};

export async function open(
	db: D1Database,
	device: NewDevice,
	place: string | null,
	now: number,
	app: "scheme" | "https" | null = null,
): Promise<{ code: string; expires: number; ticket: string | null }> {
	const code = newCode();
	const ticket = app ? random(32) : null;
	const expires = now + LINK_SECONDS;
	await db.batch([
		db.prepare("DELETE FROM links WHERE key = ? OR expires < ?").bind(device.key, now),
		db
			.prepare(
				"INSERT INTO links (code, state, key, name, kind, place, made, expires, ticket, callback) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
			)
			.bind(
				await sha256(normal(code)!),
				random(32),
				device.key,
				device.name,
				device.kind,
				place,
				now,
				expires,
				ticket ? await sha256(ticket) : null,
				app,
			),
	]);
	return { code, expires, ticket };
}

export async function byCode(db: D1Database, code: string, now: number): Promise<Link | null> {
	const letters = normal(code);
	if (!letters) {
		return null;
	}
	return db
		.prepare(
			"SELECT * FROM links WHERE code = ? AND expires >= ? AND account IS NULL AND ticket IS NULL",
		)
		.bind(await sha256(letters), now)
		.first<Link>();
}

export async function byTicket(db: D1Database, ticket: string, now: number): Promise<Link | null> {
	if (!/^[0-9a-f]{64}$/.test(ticket)) {
		return null;
	}
	return db
		.prepare("SELECT * FROM links WHERE ticket = ? AND expires >= ? AND account IS NULL")
		.bind(await sha256(ticket), now)
		.first<Link>();
}

export async function byState(db: D1Database, state: string, now: number): Promise<Link | null> {
	if (!/^[0-9a-f]{64}$/.test(state)) {
		return null;
	}
	return db
		.prepare("SELECT * FROM links WHERE state = ? AND expires >= ? AND account IS NULL")
		.bind(state, now)
		.first<Link>();
}

export async function byKey(db: D1Database, key: string): Promise<Link | null> {
	return db
		.prepare("SELECT * FROM links WHERE key = ? ORDER BY made DESC LIMIT 1")
		.bind(key)
		.first<Link>();
}

export const CLAIMING = "claiming";

export async function signedIn(
	db: D1Database,
	link: Link,
	identity: Identity,
	proof: string | null = null,
): Promise<boolean> {
	const done = await db
		.prepare(
			"UPDATE links SET signed_in = ?, proof = ? WHERE state = ? AND browser = ? AND account IS NULL",
		)
		.bind(JSON.stringify(identity), proof, link.state, link.browser)
		.run();
	return done.meta.changes === 1;
}

export async function claim(db: D1Database, link: Link): Promise<boolean> {
	const done = await db
		.prepare(
			"UPDATE links SET account = ? WHERE state = ? AND browser = ? AND signed_in = ? AND account IS NULL",
		)
		.bind(CLAIMING, link.state, link.browser, link.signed_in)
		.run();
	return done.meta.changes === 1;
}

export async function release(db: D1Database, link: Link): Promise<void> {
	await db
		.prepare("UPDATE links SET account = NULL WHERE state = ? AND account = ?")
		.bind(link.state, CLAIMING)
		.run();
}

export async function confirmed(db: D1Database, link: Link, account: string): Promise<void> {
	await db
		.prepare("UPDATE links SET account = ? WHERE state = ? AND account = ?")
		.bind(account, link.state, CLAIMING)
		.run();
}

export async function close(db: D1Database, key: string): Promise<void> {
	await db.prepare("DELETE FROM links WHERE key = ?").bind(key).run();
}

export async function cancel(db: D1Database, key: string): Promise<boolean> {
	const done = await db
		.prepare("DELETE FROM links WHERE key = ? AND account IS NULL")
		.bind(key)
		.run();
	return done.meta.changes === 1 || !(await byKey(db, key));
}

export async function bindBrowser(db: D1Database, state: string, browser: string): Promise<void> {
	await db
		.prepare("UPDATE links SET browser = ?, signed_in = NULL, proof = NULL WHERE state = ?")
		.bind(browser, state)
		.run();
}
