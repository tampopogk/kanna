import { base64url, unbase64url, utf8 } from "../src/bytes.ts";

type Value = number | string | Uint8Array | Map<Value, Value>;

function head(major: number, length: number): number[] {
	if (length < 24) {
		return [(major << 5) | length];
	}
	if (length < 256) {
		return [(major << 5) | 24, length];
	}
	return [(major << 5) | 25, length >> 8, length & 255];
}

export function encodeCbor(value: Value): Uint8Array {
	if (typeof value === "number") {
		return new Uint8Array(value >= 0 ? head(0, value) : head(1, -1 - value));
	}
	if (typeof value === "string") {
		const bytes = utf8(value);
		return new Uint8Array([...head(3, bytes.length), ...bytes]);
	}
	if (value instanceof Uint8Array) {
		return new Uint8Array([...head(2, value.length), ...value]);
	}
	const out = [...head(5, value.size)];
	for (const [k, v] of value) {
		out.push(...encodeCbor(k), ...encodeCbor(v));
	}
	return new Uint8Array(out);
}

function rawToDer(raw: Uint8Array): Uint8Array {
	const part = (bytes: Uint8Array): number[] => {
		let v = Array.from(bytes);
		while (v.length > 1 && v[0] === 0 && v[1] < 0x80) {
			v = v.slice(1);
		}
		if (v[0] >= 0x80) {
			v = [0, ...v];
		}
		return [0x02, v.length, ...v];
	};
	const body = [...part(raw.slice(0, 32)), ...part(raw.slice(32))];
	return new Uint8Array([0x30, body.length, ...body]);
}

export type Tamper = {
	origin?: string;
	rpId?: string;
	type?: string;
	flags?: number;
};

export class Authenticator {
	readonly credential: Uint8Array;
	readonly cose: Uint8Array;
	handle: string | null;
	private readonly secret: CryptoKey;

	private constructor(
		credential: Uint8Array,
		secret: CryptoKey,
		cose: Uint8Array,
		handle: string | null = null,
	) {
		this.credential = credential;
		this.secret = secret;
		this.cose = cose;
		this.handle = handle;
	}

	get publicKey(): string {
		return base64url(this.cose);
	}

	async save(): Promise<string> {
		return JSON.stringify({
			credential: base64url(this.credential),
			cose: base64url(this.cose),
			handle: this.handle,
			secret: await crypto.subtle.exportKey("jwk", this.secret),
		});
	}

	static async load(text: string): Promise<Authenticator> {
		const saved = JSON.parse(text) as {
			credential: string;
			cose: string;
			handle: string | null;
			secret: JsonWebKey;
		};
		const secret = await crypto.subtle.importKey(
			"jwk",
			saved.secret,
			{ name: "ECDSA", namedCurve: "P-256" },
			true,
			["sign"],
		);
		return new Authenticator(
			unbase64url(saved.credential)!,
			secret,
			unbase64url(saved.cose)!,
			saved.handle,
		);
	}

	static async make(): Promise<Authenticator> {
		const pair = (await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, [
			"sign",
			"verify",
		])) as CryptoKeyPair;
		const raw = new Uint8Array(
			(await crypto.subtle.exportKey("raw", pair.publicKey)) as ArrayBuffer,
		);
		const cose = encodeCbor(
			new Map<Value, Value>([
				[1, 2],
				[3, -7],
				[-1, 1],
				[-2, raw.slice(1, 33)],
				[-3, raw.slice(33, 65)],
			]),
		);
		return new Authenticator(crypto.getRandomValues(new Uint8Array(16)), pair.privateKey, cose);
	}

	get id(): string {
		return base64url(this.credential);
	}

	private async authData(rpId: string, flags: number, attested: boolean): Promise<Uint8Array> {
		const rpHash = new Uint8Array(await crypto.subtle.digest("SHA-256", utf8(rpId)));
		const out = [...rpHash, flags, 0, 0, 0, 0];
		if (attested) {
			out.push(...new Uint8Array(16), this.credential.length >> 8, this.credential.length & 255);
			out.push(...this.credential, ...this.cose);
		}
		return new Uint8Array(out);
	}

	private client(type: string, challenge: string, origin: string): Uint8Array {
		return utf8(JSON.stringify({ type, challenge, origin, crossOrigin: false }));
	}

	async create(
		options: { challenge: string; rpId: string; handle: string },
		origin: string,
		tamper: Tamper = {},
	): Promise<{ clientDataJSON: string; attestationObject: string }> {
		this.handle = options.handle;
		const data = await this.authData(tamper.rpId ?? options.rpId, tamper.flags ?? 0x45, true);
		const attestation = encodeCbor(
			new Map<Value, Value>([
				["fmt", "none"],
				["attStmt", new Map()],
				["authData", data],
			]),
		);
		return {
			clientDataJSON: base64url(
				this.client(tamper.type ?? "webauthn.create", options.challenge, tamper.origin ?? origin),
			),
			attestationObject: base64url(attestation),
		};
	}

	async get(
		options: { challenge: string; rpId: string },
		origin: string,
		tamper: Tamper = {},
	): Promise<{
		credential: string;
		clientDataJSON: string;
		authenticatorData: string;
		signature: string;
		userHandle: string | null;
	}> {
		const data = await this.authData(tamper.rpId ?? options.rpId, tamper.flags ?? 0x05, false);
		const client = this.client(
			tamper.type ?? "webauthn.get",
			options.challenge,
			tamper.origin ?? origin,
		);
		const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", client));
		const raw = new Uint8Array(
			await crypto.subtle.sign(
				{ name: "ECDSA", hash: "SHA-256" },
				this.secret,
				new Uint8Array([...data, ...hash]),
			),
		);
		return {
			credential: this.id,
			clientDataJSON: base64url(client),
			authenticatorData: base64url(data),
			signature: base64url(rawToDer(raw)),
			userHandle: this.handle,
		};
	}
}
