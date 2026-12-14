import { exports } from "cloudflare:workers";
import { hex, random, unhex, utf8 } from "../src/bytes.ts";
import { sign } from "../src/sign.ts";

export const ORIGIN = "http://localhost";

export function now(): number {
	return Math.floor(Date.now() / 1000);
}

export async function secretFromSeed(seed: string): Promise<CryptoKey> {
	const pkcs8 = new Uint8Array([...unhex("302e020100300506032b657004220420")!, ...unhex(seed)!]);
	return crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, true, ["sign"]);
}

export class Device {
	private constructor(
		readonly key: string,
		private readonly secret: CryptoKey,
		readonly name: string,
		readonly kind: string,
	) {}

	static async make(name: string, kind = "mac"): Promise<Device> {
		const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
			"sign",
			"verify",
		])) as CryptoKeyPair;
		const raw = (await crypto.subtle.exportKey("raw", pair.publicKey)) as ArrayBuffer;
		return new Device(hex(raw), pair.privateKey, name, kind);
	}

	async request(
		method: string,
		path: string,
		body?: unknown,
		options: { time?: number; origin?: string; headers?: Record<string, string> } = {},
	): Promise<Request> {
		const text = body === undefined ? "" : JSON.stringify(body);
		const time = options.time ?? now();
		const nonce = random(16);
		const signature = await sign(this.secret, method, path, time, nonce, text);
		return new Request(`${options.origin ?? ORIGIN}${path}`, {
			method,
			body: method === "GET" || body === undefined ? undefined : text,
			headers: {
				"Kanna-Key": this.key,
				"Kanna-Time": String(time),
				"Kanna-Nonce": nonce,
				"Kanna-Signature": signature,
				"Content-Type": "application/json",
				...options.headers,
			},
		});
	}

	async call(
		method: string,
		path: string,
		body?: unknown,
		options: { time?: number; origin?: string } = {},
	): Promise<{ status: number; body: any }> {
		const response = await send(await this.request(method, path, body, options));
		return { status: response.status, body: await response.json() };
	}

	async signText(text: string): Promise<string> {
		return hex(await crypto.subtle.sign("Ed25519", this.secret, new TextEncoder().encode(text)));
	}

	async removal(key: string, until: number): Promise<unknown> {
		const body = {
			at: now(),
			domain: "kanna/cloud-devices/1",
			key,
			kind: "remove",
			signer: this.key,
			until,
		};
		const signature = await crypto.subtle.sign("Ed25519", this.secret, utf8(JSON.stringify(body)));
		return { body, signature: hex(signature) };
	}

	about(): { key: string; name: string; kind: string } {
		return { key: this.key, name: this.name, kind: this.kind };
	}

	signIn(
		subject: string,
		options: { origin?: string } = {},
	): Promise<{ status: number; body: any }> {
		return this.call(
			"POST",
			"/v1/signin",
			{ provider: "test", token: subject, ...this.about() },
			options,
		);
	}
}

export function send(request: Request): Promise<Response> {
	return exports.default.fetch(request);
}

export class Browser {
	private cookie: string | null = null;

	constructor(readonly ip = "198.51.100.7") {}

	async go(
		method: "GET" | "POST",
		path: string,
		fields?: Record<string, string>,
	): Promise<Response> {
		const headers: Record<string, string> = {
			"Content-Type": "application/x-www-form-urlencoded",
			"CF-Connecting-IP": this.ip,
		};
		if (this.cookie) {
			headers.Cookie = this.cookie;
		}
		const url = `${ORIGIN}${path}`;
		const response =
			method === "GET"
				? await send(new Request(url, { redirect: "manual", headers }))
				: await send(
						new Request(url, {
							method: "POST",
							redirect: "manual",
							body: new URLSearchParams(fields ?? {}).toString(),
							headers,
						}),
					);
		const set = response.headers.get("Set-Cookie");
		if (set) {
			this.cookie = set.split(";")[0];
		}
		return response;
	}
}

export function browse(
	method: "GET" | "POST",
	path: string,
	fields?: Record<string, string>,
	ip = "198.51.100.7",
): Promise<Response> {
	return new Browser(ip).go(method, path, fields);
}
