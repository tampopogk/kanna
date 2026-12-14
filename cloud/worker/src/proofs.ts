import { base64url, random, utf8 } from "./bytes.ts";
import { appleNonce, Refused } from "./identity.ts";

export const TEST_ISSUER = "https://kanna.test";
export const TEST_AUDIENCE = "kanna.test";
export const TEST_PHONE_AUDIENCE = "kanna.test.phone";
export const DOMAIN = "kanna/cloud-devices/1";

export type Proof =
	| { provider: "apple" | "test"; token: string; random: string }
	| {
			provider: "passkey";
			r: string;
			phone: boolean;
			at: number;
			credential: string;
			clientDataJSON: string;
			authenticatorData: string;
			signature: string;
	  };

type Jwk = JsonWebKey & { kid?: string };
const RSA = { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" } as const;

async function testKey(db: D1Database): Promise<{ kid: string; key: CryptoKey }> {
	let row = await db.prepare("SELECT kid, private FROM test_keys LIMIT 1").first<{
		kid: string;
		private: string;
	}>();
	if (!row) {
		const pair = (await crypto.subtle.generateKey(
			{ ...RSA, modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]) },
			true,
			["sign", "verify"],
		)) as CryptoKeyPair;
		const kid = random(8);
		const secret = JSON.stringify(await crypto.subtle.exportKey("jwk", pair.privateKey));
		const shown = (await crypto.subtle.exportKey("jwk", pair.publicKey)) as Jwk;
		const open = JSON.stringify({
			kty: shown.kty,
			n: shown.n,
			e: shown.e,
			kid,
			alg: "RS256",
			use: "sig",
		});
		await db
			.prepare(
				"INSERT INTO test_keys (kid, private, public) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
			)
			.bind(kid, secret, open)
			.run();
		row = await db.prepare("SELECT kid, private FROM test_keys LIMIT 1").first<{
			kid: string;
			private: string;
		}>();
	}
	const key = await crypto.subtle.importKey("jwk", JSON.parse(row!.private), RSA, false, ["sign"]);
	return { kid: row!.kid, key };
}

export async function testKeys(db: D1Database): Promise<{ keys: Jwk[] }> {
	await testKey(db);
	const rows = await db.prepare("SELECT public FROM test_keys").all<{ public: string }>();
	return { keys: rows.results.map((r) => JSON.parse(r.public) as Jwk) };
}

export async function testProof(
	db: D1Database,
	subject: string,
	key: string,
	phone: boolean,
	given: string | null,
	now: number,
): Promise<Proof> {
	const { kid, key: secret } = await testKey(db);
	const nonceRandom = given ?? random(16);
	const header = base64url(utf8(JSON.stringify({ alg: "RS256", kid, typ: "JWT" })));
	const claims = base64url(
		utf8(
			JSON.stringify({
				iss: TEST_ISSUER,
				aud: phone ? TEST_PHONE_AUDIENCE : TEST_AUDIENCE,
				sub: subject,
				iat: now,
				exp: now + 600,
				nonce: await appleNonce(key, nonceRandom),
			}),
		),
	);
	const signature = await crypto.subtle.sign(RSA, secret, utf8(`${header}.${claims}`));
	return {
		provider: "test",
		token: `${header}.${claims}.${base64url(signature)}`,
		random: nonceRandom,
	};
}

export function parse(text: string | null): Proof | null {
	if (!text) {
		return null;
	}
	try {
		return JSON.parse(text) as Proof;
	} catch {
		return null;
	}
}

export type Removal = {
	body: { domain: string; kind: string; key: string; until: number; at: number; signer: string };
	signature: string;
};

export function removal(given: unknown, signer: string, key: string): Removal {
	const shown = (given ?? {}) as Partial<Removal>;
	const body = shown.body;
	const bad = () =>
		new Refused(400, "bad_request", "removing another device takes a removal it signed");
	if (
		!body ||
		typeof shown.signature !== "string" ||
		!/^[0-9a-f]{128}$/.test(shown.signature) ||
		body.domain !== DOMAIN ||
		body.kind !== "remove" ||
		body.signer !== signer ||
		body.key !== key ||
		typeof body.until !== "number" ||
		typeof body.at !== "number"
	) {
		throw bad();
	}
	return {
		body: {
			domain: body.domain,
			kind: body.kind,
			key: body.key,
			until: body.until,
			at: body.at,
			signer: body.signer,
		},
		signature: shown.signature,
	};
}
