import { base64url, unbase64url, unhex, utf8 } from "./bytes.ts";
import { Refused } from "./identity.ts";

export const CHALLENGE_DOMAIN = "kanna/cloud/passkey/1";
export const WAY_DOMAIN = "kanna/cloud/way/1";
export const WAY_REMOVED_DOMAIN = "kanna/cloud/way-removed/1";

export const ES256 = -7;
export const EDDSA = -8;

type Cbor = number | bigint | string | Uint8Array | Cbor[] | Map<Cbor, Cbor> | boolean | null;

function bad(what: string): Refused {
	return new Refused(400, "bad_passkey", `the passkey's ${what} isn't valid`);
}

export function decodeCbor(bytes: Uint8Array, at = 0): { value: Cbor; end: number } {
	const need = (n: number) => {
		if (at + n > bytes.length) {
			throw bad("data");
		}
	};
	need(1);
	const first = bytes[at++];
	const major = first >> 5;
	const minor = first & 31;
	let length: number;
	if (minor < 24) {
		length = minor;
	} else if (minor === 24) {
		need(1);
		length = bytes[at++];
	} else if (minor === 25) {
		need(2);
		length = (bytes[at] << 8) | bytes[at + 1];
		at += 2;
	} else if (minor === 26) {
		need(4);
		length =
			((bytes[at] << 24) >>> 0) + (bytes[at + 1] << 16) + (bytes[at + 2] << 8) + bytes[at + 3];
		at += 4;
	} else {
		throw bad("data");
	}
	switch (major) {
		case 0:
			return { value: length, end: at };
		case 1:
			return { value: -1 - length, end: at };
		case 2: {
			need(length);
			return { value: bytes.slice(at, at + length), end: at + length };
		}
		case 3: {
			need(length);
			return { value: new TextDecoder().decode(bytes.slice(at, at + length)), end: at + length };
		}
		case 4: {
			const items: Cbor[] = [];
			for (let i = 0; i < length; i++) {
				const item = decodeCbor(bytes, at);
				items.push(item.value);
				at = item.end;
			}
			return { value: items, end: at };
		}
		case 5: {
			const map = new Map<Cbor, Cbor>();
			for (let i = 0; i < length; i++) {
				const k = decodeCbor(bytes, at);
				const v = decodeCbor(bytes, k.end);
				map.set(k.value, v.value);
				at = v.end;
			}
			return { value: map, end: at };
		}
		case 7:
			if (minor === 20 || minor === 21) {
				return { value: minor === 21, end: at };
			}
			if (minor === 22) {
				return { value: null, end: at };
			}
			throw bad("data");
		default:
			throw bad("data");
	}
}

export async function challengeFor(
	key: string,
	r: string,
	phone: boolean,
	at: number,
): Promise<string> {
	const k = unhex(key);
	const rand = unhex(r);
	if (!k || k.length !== 32 || !rand || rand.length !== 32) {
		throw bad("challenge");
	}
	const time = new Uint8Array(8);
	new DataView(time.buffer).setBigUint64(0, BigInt(at));
	const data = new Uint8Array([...utf8(CHALLENGE_DOMAIN), ...k, ...rand, phone ? 1 : 0, ...time]);
	return base64url(await crypto.subtle.digest("SHA-256", data));
}

export type Relying = { rpId: string; origin: string };

type Auth = {
	rpIdHash: Uint8Array;
	flags: number;
	counter: number;
	credential: { id: Uint8Array; key: Uint8Array } | null;
};

const UP = 0x01;
const UV = 0x04;
const AT = 0x40;

function authData(bytes: Uint8Array): Auth {
	if (bytes.length < 37) {
		throw bad("authenticator data");
	}
	const flags = bytes[32];
	const counter = ((bytes[33] << 24) >>> 0) + (bytes[34] << 16) + (bytes[35] << 8) + bytes[36];
	let credential: Auth["credential"] = null;
	if (flags & AT) {
		if (bytes.length < 55) {
			throw bad("authenticator data");
		}
		const length = (bytes[53] << 8) | bytes[54];
		const id = bytes.slice(55, 55 + length);
		if (id.length !== length) {
			throw bad("authenticator data");
		}
		const cose = decodeCbor(bytes, 55 + length);
		credential = { id, key: bytes.slice(55 + length, cose.end) };
	}
	return { rpIdHash: bytes.slice(0, 32), flags, counter, credential };
}

async function checkAuth(auth: Auth, relying: Relying): Promise<void> {
	const expected = new Uint8Array(await crypto.subtle.digest("SHA-256", utf8(relying.rpId)));
	if (!crypto.subtle.timingSafeEqual(expected, auth.rpIdHash)) {
		throw bad("relying party");
	}
	if (!(auth.flags & UP) || !(auth.flags & UV)) {
		throw new Refused(400, "bad_passkey", "the passkey didn't check it was you");
	}
}

function checkClient(
	clientDataJSON: Uint8Array,
	type: "webauthn.get" | "webauthn.create",
	challenge: string,
	relying: Relying,
): void {
	let client: { type?: unknown; challenge?: unknown; origin?: unknown };
	try {
		client = JSON.parse(new TextDecoder().decode(clientDataJSON));
	} catch {
		throw bad("client data");
	}
	if (client.type !== type) {
		throw bad("client data");
	}
	if (client.challenge !== challenge) {
		throw new Refused(400, "bad_challenge", "the passkey signed another challenge");
	}
	if (client.origin !== relying.origin) {
		throw bad("origin");
	}
}

export type PublicKey = { alg: number; cose: string };

async function importCose(cose: string): Promise<{ key: CryptoKey; alg: number }> {
	const bytes = unbase64url(cose);
	if (!bytes) {
		throw bad("public key");
	}
	const map = decodeCbor(bytes).value;
	if (!(map instanceof Map)) {
		throw bad("public key");
	}
	const kty = map.get(1);
	const alg = map.get(3);
	const x = map.get(-2);
	if (kty === 2 && alg === ES256 && map.get(-1) === 1) {
		const y = map.get(-3);
		if (
			!(x instanceof Uint8Array) ||
			!(y instanceof Uint8Array) ||
			x.length !== 32 ||
			y.length !== 32
		) {
			throw bad("public key");
		}
		const raw = new Uint8Array([4, ...x, ...y]);
		return {
			key: await crypto.subtle.importKey(
				"raw",
				raw,
				{ name: "ECDSA", namedCurve: "P-256" },
				false,
				["verify"],
			),
			alg: ES256,
		};
	}
	if (kty === 1 && alg === EDDSA && map.get(-1) === 6) {
		if (!(x instanceof Uint8Array) || x.length !== 32) {
			throw bad("public key");
		}
		return {
			key: await crypto.subtle.importKey("raw", x, { name: "Ed25519" }, false, ["verify"]),
			alg: EDDSA,
		};
	}
	throw new Refused(400, "bad_passkey", "the passkey's algorithm isn't ES256 or Ed25519");
}

function derToRaw(der: Uint8Array): Uint8Array {
	const fail = () => bad("signature");
	let at = 0;
	if (der[at++] !== 0x30) {
		throw fail();
	}
	let length = der[at++];
	if (length & 0x80) {
		at += length & 0x7f;
	}
	const part = (): Uint8Array => {
		if (der[at++] !== 0x02) {
			throw fail();
		}
		length = der[at++];
		let value = der.slice(at, at + length);
		at += length;
		while (value.length > 32 && value[0] === 0) {
			value = value.slice(1);
		}
		if (value.length > 32) {
			throw fail();
		}
		const out = new Uint8Array(32);
		out.set(value, 32 - value.length);
		return out;
	};
	const r = part();
	const s = part();
	return new Uint8Array([...r, ...s]);
}

async function verifySignature(
	publicKey: string,
	signature: Uint8Array,
	data: Uint8Array,
): Promise<boolean> {
	const { key, alg } = await importCose(publicKey);
	if (alg === ES256) {
		return crypto.subtle.verify(
			{ name: "ECDSA", hash: "SHA-256" },
			key,
			derToRaw(signature) as Uint8Array<ArrayBuffer>,
			data as Uint8Array<ArrayBuffer>,
		);
	}
	return crypto.subtle.verify(
		"Ed25519",
		key,
		signature as Uint8Array<ArrayBuffer>,
		data as Uint8Array<ArrayBuffer>,
	);
}

export type Registration = { clientDataJSON: string; attestationObject: string };
export type Made = { credential: string; publicKey: string; alg: number };

export async function verifyRegistration(
	given: Registration,
	challenge: string,
	relying: Relying,
): Promise<Made> {
	const client = unbase64url(given.clientDataJSON);
	const attestation = unbase64url(given.attestationObject);
	if (!client || !attestation) {
		throw bad("registration");
	}
	checkClient(client, "webauthn.create", challenge, relying);
	const object = decodeCbor(attestation).value;
	if (!(object instanceof Map) || !(object.get("authData") instanceof Uint8Array)) {
		throw bad("registration");
	}
	const auth = authData(object.get("authData") as Uint8Array);
	await checkAuth(auth, relying);
	if (!auth.credential) {
		throw bad("registration");
	}
	const publicKey = base64url(auth.credential.key);
	const { alg } = await importCose(publicKey);
	return { credential: base64url(auth.credential.id), publicKey, alg };
}

export type Assertion = {
	credential: string;
	clientDataJSON: string;
	authenticatorData: string;
	signature: string;
	userHandle?: string | null;
};

export async function verifyAssertion(
	given: Assertion,
	publicKey: string,
	challenge: string,
	relying: Relying,
): Promise<{ counter: number }> {
	const client = unbase64url(given.clientDataJSON);
	const data = unbase64url(given.authenticatorData);
	const signature = unbase64url(given.signature);
	if (!client || !data || !signature) {
		throw bad("assertion");
	}
	checkClient(client, "webauthn.get", challenge, relying);
	const auth = authData(data);
	await checkAuth(auth, relying);
	const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", client));
	if (!(await verifySignature(publicKey, signature, new Uint8Array([...data, ...hash])))) {
		throw new Refused(401, "bad_passkey", "the passkey's signature isn't valid");
	}
	return { counter: auth.counter };
}

export function assertionOf(body: unknown): Assertion {
	const given = (body ?? {}) as Record<string, unknown>;
	const text = (name: string, max: number) => {
		const value = given[name];
		if (typeof value !== "string" || !value || value.length > max) {
			throw bad(name);
		}
		return value;
	};
	return {
		credential: text("credential", 1400),
		clientDataJSON: text("clientDataJSON", 4096),
		authenticatorData: text("authenticatorData", 4096),
		signature: text("signature", 512),
		userHandle: typeof given.userHandle === "string" ? given.userHandle : null,
	};
}

export function registrationOf(body: unknown): Registration {
	const given = (body ?? {}) as Record<string, unknown>;
	for (const name of ["clientDataJSON", "attestationObject"]) {
		const value = given[name];
		if (typeof value !== "string" || !value || value.length > 16384) {
			throw bad(name);
		}
	}
	return {
		clientDataJSON: given.clientDataJSON as string,
		attestationObject: given.attestationObject as string,
	};
}

export function wayStatement(credential: string, publicKey: string, way: string): string {
	return [WAY_DOMAIN, credential, publicKey, way].join("\n");
}

export function wayRemovedStatement(account: string, credential: string): string {
	return [WAY_REMOVED_DOMAIN, account, "passkey", credential].join("\n");
}
