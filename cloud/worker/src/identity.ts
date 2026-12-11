import { sha256, unbase64url, utf8 } from "./bytes.ts";

export type Identity = {
	provider: "apple" | "github" | "test";
	subject: string;
	email: string | null;
};

export class Refused extends Error {
	constructor(
		readonly status: number,
		readonly code: string,
		message: string,
	) {
		super(message);
	}
}

export const APPLE_ISSUER = "https://appleid.apple.com";
const APPLE_KEYS = "https://appleid.apple.com/auth/keys";

type Jwk = JsonWebKey & { kid?: string };
let appleKeys: { keys: Jwk[]; until: number } | null = null;

export async function fetchAppleKeys(now: number): Promise<Jwk[]> {
	if (appleKeys && appleKeys.until > now) {
		return appleKeys.keys;
	}
	const response = await fetch(APPLE_KEYS);
	if (!response.ok) {
		throw new Refused(
			502,
			"apple_unreachable",
			"Apple's keys can't be fetched just now; try again",
		);
	}
	const keys = ((await response.json()) as { keys: Jwk[] }).keys;
	appleKeys = { keys, until: now + 3600 };
	return keys;
}

export function appleNonce(key: string, random: string): Promise<string> {
	return sha256(`${key}.${random}`);
}

type Claims = {
	iss?: string;
	aud?: string | string[];
	exp?: number;
	sub?: string;
	nonce?: string;
	email?: string;
};

export async function verifyAppleToken(
	token: string,
	audiences: string[],
	nonce: string,
	now: number,
	keys: (now: number) => Promise<Jwk[]>,
): Promise<Identity> {
	const parts = token.split(".");
	const bad = () => new Refused(401, "bad_token", "Apple's sign-in token isn't valid");
	if (parts.length !== 3) {
		throw bad();
	}
	const [head, body, sig] = parts.map(unbase64url);
	if (!head || !body || !sig) {
		throw bad();
	}
	let header: { alg?: string; kid?: string };
	let claims: Claims;
	try {
		header = JSON.parse(new TextDecoder().decode(head));
		claims = JSON.parse(new TextDecoder().decode(body));
	} catch {
		throw bad();
	}
	if (header.alg !== "RS256") {
		throw bad();
	}
	const jwk = (await keys(now)).find((k) => k.kid === header.kid);
	if (!jwk) {
		throw bad();
	}
	const key = await crypto.subtle.importKey(
		"jwk",
		{ kty: jwk.kty, n: jwk.n, e: jwk.e },
		{ name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
		false,
		["verify"],
	);
	if (
		!(await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, sig, utf8(`${parts[0]}.${parts[1]}`)))
	) {
		throw bad();
	}
	const aud = Array.isArray(claims.aud) ? claims.aud : [claims.aud];
	if (claims.iss !== APPLE_ISSUER || !aud.some((a) => a !== undefined && audiences.includes(a))) {
		throw bad();
	}
	if (typeof claims.exp !== "number" || claims.exp < now) {
		throw new Refused(401, "expired_token", "Apple's sign-in token has expired: sign in again");
	}
	if (!claims.sub || claims.nonce !== nonce) {
		throw bad();
	}
	return { provider: "apple", subject: claims.sub, email: claims.email ?? null };
}

export type GitHubApp = { clientId: string; clientSecret: string };

export async function gitHubIdentity(
	app: GitHubApp,
	code: string,
	extra: { verifier?: string; redirect?: string },
): Promise<Identity> {
	const form: Record<string, string> = {
		client_id: app.clientId,
		client_secret: app.clientSecret,
		code,
	};
	if (extra.verifier) {
		form.code_verifier = extra.verifier;
	}
	if (extra.redirect) {
		form.redirect_uri = extra.redirect;
	}
	const traded = await fetch("https://github.com/login/oauth/access_token", {
		method: "POST",
		headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded" },
		body: new URLSearchParams(form).toString(),
	});
	const token = traded.ok
		? ((await traded.json()) as { access_token?: string }).access_token
		: undefined;
	if (!token) {
		throw new Refused(401, "bad_code", "GitHub didn't accept the sign-in: sign in again");
	}
	const user = await fetch("https://api.github.com/user", {
		headers: {
			Authorization: `Bearer ${token}`,
			Accept: "application/vnd.github+json",
			"User-Agent": "kanna-cloud",
		},
	});
	if (!user.ok) {
		throw new Refused(502, "github_unreachable", "GitHub didn't say who signed in; try again");
	}
	const who = (await user.json()) as { id?: number; email?: string | null };
	if (typeof who.id !== "number") {
		throw new Refused(502, "github_unreachable", "GitHub didn't say who signed in; try again");
	}
	return { provider: "github", subject: String(who.id), email: who.email ?? null };
}

export function testIdentity(subject: string): Identity {
	const name = subject.trim();
	if (!/^[A-Za-z0-9._@-]{1,64}$/.test(name)) {
		throw new Refused(400, "bad_token", "a test identity is a name of letters, digits and . _ @ -");
	}
	return { provider: "test", subject: name, email: null };
}
