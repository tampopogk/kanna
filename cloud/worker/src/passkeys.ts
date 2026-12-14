import * as accounts from "./accounts.ts";
import { random } from "./bytes.ts";
import { type Identity, Refused } from "./identity.ts";
import type { Proof } from "./proofs.ts";
import { verify } from "./sign.ts";
import {
	type Assertion,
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

type Challenge = {
	r: string;
	key: string;
	purpose: Purpose;
	account: string | null;
	handle: string | null;
	expires: number;
};

export function relying(url: URL): Relying {
	return { rpId: url.hostname, origin: url.origin };
}

export async function issue(
	db: D1Database,
	key: string,
	purpose: Purpose,
	now: number,
	account: string | null = null,
	handle: string | null = null,
): Promise<{ r: string; challenge: string; expires: number }> {
	const r = random(32);
	const expires = now + CHALLENGE_SECONDS;
	await db.batch([
		db
			.prepare("DELETE FROM passkey_challenges WHERE expires < ? OR (key = ? AND purpose = ?)")
			.bind(now, key, purpose),
		db
			.prepare(
				"INSERT INTO passkey_challenges (r, key, purpose, account, handle, expires) VALUES (?, ?, ?, ?, ?, ?)",
			)
			.bind(r, key, purpose, account, handle, expires),
	]);
	return { r, challenge: await challengeFor(key, r), expires };
}

export async function pending(db: D1Database, r: string, now: number): Promise<Challenge | null> {
	const row = await db
		.prepare(
			"SELECT r, key, purpose, account, handle, expires FROM passkey_challenges WHERE r = ? AND purpose = 'create'",
		)
		.bind(r)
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
						"DELETE FROM passkey_challenges WHERE r = ? AND key = ? AND purpose = ? RETURNING r, key, purpose, account, handle, expires",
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

export async function signIn(
	db: D1Database,
	key: string,
	r: unknown,
	assertion: Assertion,
	at: Relying,
	now: number,
): Promise<{ identity: Identity; proof: Proof }> {
	await take(db, r, key, "get", now);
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
	await verifyAssertion(assertion, found.public_key, await challengeFor(key, r as string), at);
	return {
		identity: { provider: "passkey", subject: assertion.credential, email: null },
		proof: {
			provider: "passkey",
			r: r as string,
			credential: assertion.credential,
			clientDataJSON: assertion.clientDataJSON,
			authenticatorData: assertion.authenticatorData,
			signature: assertion.signature,
		},
	};
}

export async function begin(
	db: D1Database,
	key: string,
	account: string | null,
	now: number,
): Promise<{
	r: string;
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
	const issued = await issue(db, key, "create", now, id, handle);
	return { ...issued, account: id, handle, exclude, made };
}

export async function add(
	db: D1Database,
	key: string,
	onAccount: string | null,
	body: { r?: unknown; name?: unknown; signature?: unknown },
	registration: Registration,
	at: Relying,
	now: number,
): Promise<Made & { account: string }> {
	const challenge = await take(db, body.r, key, "create", now);
	const made = await verifyRegistration(registration, await challengeFor(key, challenge.r), at);
	const name =
		typeof body.name === "string" && body.name.trim() && body.name.length <= 80
			? body.name.trim()
			: "Passkey";
	const account = challenge.account!;
	if (onAccount) {
		if (onAccount !== account) {
			throw new Refused(409, "other_account", "this device moved to another account: start again");
		}
		const statement = wayStatement(account, made.credential, made.publicKey);
		if (typeof body.signature !== "string" || !(await verify(key, body.signature, statement))) {
			throw new Refused(
				400,
				"bad_statement",
				"adding a passkey needs this device's signature over it",
			);
		}
		await accounts.addPasskey(
			db,
			account,
			null,
			{ ...made, name, addedBy: key, statement: body.signature },
			now,
		);
	} else {
		await accounts.addPasskey(
			db,
			account,
			{ handle: challenge.handle! },
			{ ...made, name, addedBy: null, statement: null },
			now,
		);
	}
	return { ...made, account };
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
