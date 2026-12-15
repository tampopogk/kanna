import { hex, sha256, unhex, utf8 } from "./bytes.ts";

export const DOMAIN = "kanna/cloud/1";
export const SKEW_SECONDS = 120;
export const REMEMBER_SECONDS = 300;

export function message(
	method: string,
	path: string,
	time: string,
	nonce: string,
	bodyHash: string,
): string {
	return [DOMAIN, method.toUpperCase(), path, time, nonce, bodyHash].join("\n");
}

export async function verify(key: string, signature: string, text: string): Promise<boolean> {
	const raw = unhex(key);
	const sig = unhex(signature);
	if (!raw || raw.length !== 32 || !sig || sig.length !== 64) {
		return false;
	}
	try {
		const imported = await crypto.subtle.importKey("raw", raw, { name: "Ed25519" }, false, [
			"verify",
		]);
		return await crypto.subtle.verify({ name: "Ed25519" }, imported, sig, utf8(text));
	} catch {
		return false;
	}
}

export type Signed = { key: string; body: string };

export type SignatureFailure = { status: number; code: string; message: string };

export async function check(
	request: Request,
	now: number,
	seen: (hash: string, expires: number) => Promise<boolean>,
): Promise<Signed | SignatureFailure> {
	const key = request.headers.get("Kanna-Key") ?? "";
	const time = request.headers.get("Kanna-Time") ?? "";
	const nonce = request.headers.get("Kanna-Nonce") ?? "";
	const signature = request.headers.get("Kanna-Signature") ?? "";
	if (!key || !time || !signature || !/^[0-9a-f]{32}$/.test(nonce)) {
		return { status: 401, code: "unsigned", message: "the request isn't signed by a device key" };
	}
	const at = Number(time);
	if (!/^\d+$/.test(time) || Math.abs(now - at) > SKEW_SECONDS) {
		return {
			status: 401,
			code: "clock",
			message: "the request's time is more than two minutes off: check this machine's clock",
		};
	}
	const body = await request.text();
	const url = new URL(request.url);
	const text = message(request.method, url.pathname + url.search, time, nonce, await sha256(body));
	if (!(await verify(key, signature, text))) {
		return {
			status: 401,
			code: "bad_signature",
			message: "the request's signature doesn't match its key",
		};
	}
	if (!(await seen(await sha256(`${key}.${nonce}`), now + REMEMBER_SECONDS))) {
		return { status: 401, code: "replayed", message: "this request was already made" };
	}
	return { key, body };
}

export function failed(result: Signed | SignatureFailure): result is SignatureFailure {
	return "status" in result;
}

export async function sign(
	secret: CryptoKey,
	method: string,
	path: string,
	time: number,
	nonce: string,
	body: string,
): Promise<string> {
	const text = message(method, path, String(time), nonce, await sha256(body));
	return hex(await crypto.subtle.sign({ name: "Ed25519" }, secret, utf8(text)));
}
