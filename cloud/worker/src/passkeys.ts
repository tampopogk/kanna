import * as accounts from "./accounts.ts";
import { random } from "./bytes.ts";
import { type Identity, Refused } from "./identity.ts";
import type { Proof } from "./proofs.ts";
import { verify } from "./sign.ts";
import {
	type Assertion,
	assertionOf,
	challengeFor,
	type Made,
	type Registration,
	type Relying,
	verifyAssertion,
	verifyRegistration,
	wayRemovedStatement,
	wayStatement,
} from "./webauthn.ts";

export const CHALLENGE_SECONDS = 300;

type Purpose = "get" | "create";

export type Challenge = {
	r: string;
	key: string;
	purpose: Purpose;
	account: string | null;
	handle: string | null;
	phone: number;
	at: number;
	expires: number;
};

const COLUMNS = "r, key, purpose, account, handle, phone, at, expires";

export function relying(url: URL): Relying {
	return { rpId: url.hostname, origin: url.origin };
}

export function challengeOf(row: Challenge): Promise<string> {
	return challengeFor(row.key, row.r, row.phone === 1, row.at);
}

export async function issue(
	db: D1Database,
	key: string,
	purpose: Purpose,
	phone: boolean,
	now: number,
	account: string | null = null,
	handle: string | null = null,
): Promise<{ r: string; at: number; phone: boolean; challenge: string; expires: number }> {
	const r = random(32);
	const expires = now + CHALLENGE_SECONDS;
	await db.batch([
		db
			.prepare("DELETE FROM passkey_challenges WHERE expires < ? OR (key = ? AND purpose = ?)")
			.bind(now, key, purpose),
		db
			.prepare(`INSERT INTO passkey_challenges (${COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?)`)
			.bind(r, key, purpose, account, handle, phone ? 1 : 0, now, expires),
	]);
	return { r, at: now, phone, challenge: await challengeFor(key, r, phone, now), expires };
}

export async function pending(
	db: D1Database,
	r: string,
	purpose: Purpose,
	now: number,
): Promise<Challenge | null> {
	const row = await db
		.prepare(`SELECT ${COLUMNS} FROM passkey_challenges WHERE r = ? AND purpose = ?`)
		.bind(r, purpose)
		.first<Challenge>();
	return row && row.expires >= now ? row : null;
}

async function take(
	db: D1Database,
	r: unknown,
	key: string,
	purpose: Purpose,
	now: number,
): Promise<Challenge> {
	const row =
		typeof r === "string"
			? await db
					.prepare(
						`DELETE FROM passkey_challenges WHERE r = ? AND key = ? AND purpose = ? RETURNING ${COLUMNS}`,
					)
					.bind(r, key, purpose)
					.first<Challenge>()
			: null;
	if (!row || row.expires < now) {
		throw new Refused(
			410,
			"expired",
			"the passkey's challenge has expired or was used: start again",
		);
	}
	return row;
}

function proofOf(row: Challenge, assertion: Assertion): Proof {
	return {
		provider: "passkey",
		r: row.r,
		phone: row.phone === 1,
		at: row.at,
		credential: assertion.credential,
		clientDataJSON: assertion.clientDataJSON,
		authenticatorData: assertion.authenticatorData,
		signature: assertion.signature,
	};
}

export async function signIn(
	db: D1Database,
	key: string,
	r: unknown,
	assertion: Assertion,
	at: Relying,
	now: number,
): Promise<{ identity: Identity; proof: Proof }> {
	const row = await take(db, r, key, "get", now);
	const found = await accounts.passkey(db, assertion.credential);
	if (!found || found.removed !== null) {
		throw new Refused(403, "no_passkey", "that passkey isn't on a Kanna Cloud account");
	}
	if (
		assertion.userHandle &&
		assertion.userHandle !== (await accounts.handleOf(db, found.account))
	) {
		throw new Refused(403, "no_passkey", "that passkey isn't on a Kanna Cloud account");
	}
	await verifyAssertion(assertion, found.public_key, await challengeOf(row), at);
	return {
		identity: { provider: "passkey", subject: assertion.credential, email: null },
		proof: proofOf(row, assertion),
	};
}

export async function begin(
	db: D1Database,
	key: string,
	phone: boolean,
	account: string | null,
	now: number,
): Promise<{
	r: string;
	at: number;
	phone: boolean;
	challenge: string;
	expires: number;
	account: string;
	handle: string;
	exclude: string[];
	made: boolean;
}> {
	const made = !account;
	const id = account ?? `acct-${random(8)}`;
	const handle = account ? await accounts.handleOf(db, account) : accounts.newHandle();
	const exclude = account
		? (await accounts.passkeys(db, account))
				.filter((p) => p.removed === null)
				.map((p) => p.credential)
		: [];
	const issued = await issue(db, key, "create", phone, now, id, handle);
	return { ...issued, account: id, handle, exclude, made };
}

export async function made(row: Challenge, registration: Registration, at: Relying): Promise<Made> {
	return verifyRegistration(registration, await challengeOf(row), at);
}

export async function add(
	db: D1Database,
	key: string,
	onAccount: string | null,
	body: { r?: unknown; name?: unknown; link?: unknown; signature?: unknown; way?: unknown },
	registration: Registration,
	at: Relying,
	now: number,
): Promise<Made & { account: string }> {
	const challenge = await take(db, body.r, key, "create", now);
	const created = await made(challenge, registration, at);
	const name =
		typeof body.name === "string" && body.name.trim() && body.name.length <= 80
			? body.name.trim()
			: "Passkey";
	const account = challenge.account!;
	if (onAccount) {
		if (onAccount !== account) {
			throw new Refused(409, "other_account", "this device moved to another account: start again");
		}
		const given = (body.link ?? null) as { r?: unknown } | null;
		if (!given) {
			throw new Refused(
				400,
				"no_link",
				"adding a passkey needs the new passkey's signature over this device's key",
			);
		}
		const linking = assertionOf(given);
		if (linking.credential !== created.credential) {
			throw new Refused(400, "no_link", "the link was signed by another passkey");
		}
		const way = typeof body.way === "string" && body.way.length <= 200 ? body.way : "";
		const statement = wayStatement(created.credential, created.publicKey, way);
		if (
			!way ||
			typeof body.signature !== "string" ||
			!(await verify(key, body.signature, statement))
		) {
			throw new Refused(
				400,
				"bad_statement",
				"adding a passkey needs this device's signature over it, naming its own way in",
			);
		}
		const row = await take(db, given.r, key, "get", now);
		await verifyAssertion(linking, created.publicKey, await challengeOf(row), at);
		await accounts.addPasskey(
			db,
			account,
			null,
			{
				...created,
				name,
				addedBy: key,
				link: proofOf(row, linking),
				statement: body.signature,
				way,
			},
			now,
		);
	} else {
		await accounts.addPasskey(
			db,
			account,
			{ handle: challenge.handle! },
			{ ...created, name, addedBy: null, link: null, statement: null, way: null },
			now,
		);
	}
	return { ...created, account };
}

export async function remove(
	db: D1Database,
	key: string,
	account: string,
	body: { credential?: unknown; signature?: unknown },
	now: number,
): Promise<void> {
	if (typeof body.credential !== "string") {
		throw new Refused(400, "bad_request", "name the passkey to remove");
	}
	const statement = wayRemovedStatement(account, body.credential);
	if (typeof body.signature !== "string" || !(await verify(key, body.signature, statement))) {
		throw new Refused(400, "bad_statement", "removing a passkey needs this device's signature");
	}
	if (!(await accounts.removePasskey(db, account, body.credential, key, body.signature, now))) {
		throw new Refused(404, "no_passkey", "no such passkey on this account");
	}
}
