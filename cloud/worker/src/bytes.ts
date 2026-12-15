const encoder = new TextEncoder();

export function utf8(text: string): Uint8Array<ArrayBuffer> {
	return encoder.encode(text);
}

export function hex(bytes: ArrayBuffer | Uint8Array): string {
	return Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");
}

export function unhex(text: string): Uint8Array<ArrayBuffer> | null {
	if (text.length % 2 !== 0 || !/^[0-9a-f]*$/.test(text)) {
		return null;
	}
	const out = new Uint8Array(text.length / 2);
	for (let i = 0; i < out.length; i++) {
		out[i] = parseInt(text.slice(i * 2, i * 2 + 2), 16);
	}
	return out;
}

export function base64url(bytes: ArrayBuffer | Uint8Array): string {
	let text = "";
	for (const b of new Uint8Array(bytes)) {
		text += String.fromCharCode(b);
	}
	return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function unbase64url(text: string): Uint8Array<ArrayBuffer> | null {
	try {
		const plain = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
		return Uint8Array.from(plain, (c) => c.charCodeAt(0));
	} catch {
		return null;
	}
}

export async function sha256(data: string | Uint8Array<ArrayBuffer>): Promise<string> {
	return hex(await crypto.subtle.digest("SHA-256", typeof data === "string" ? utf8(data) : data));
}

export function random(bytes: number): string {
	return hex(crypto.getRandomValues(new Uint8Array(bytes)));
}

export function same(a: string, b: string): boolean {
	const x = utf8(a);
	const y = utf8(b);
	if (x.length !== y.length) {
		return false;
	}
	return crypto.subtle.timingSafeEqual(x, y);
}
