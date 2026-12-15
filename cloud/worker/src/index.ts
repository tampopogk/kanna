import { env } from "cloudflare:workers";
import * as accounts from "./accounts.ts";
import * as apps from "./apps.ts";
import { random, same, sha256 } from "./bytes.ts";
import {
	appleNonce,
	fetchAppleKeys,
	type Identity,
	Refused,
	testIdentity,
	verifyAppleToken,
} from "./identity.ts";
import * as links from "./links.ts";
import * as pages from "./pages.ts";
import * as passkeys from "./passkeys.ts";
import { assertionOf, registrationOf } from "./webauthn.ts";
import * as proofs from "./proofs.ts";
import { remoteOf } from "./remote.ts";
import { check, failed } from "./sign.ts";

export { Remote } from "./remote.ts";

type Ctx = ExecutionContext & {
	exports: { Remote: DurableObjectNamespace<import("./remote.ts").Remote> };
};

function json(value: unknown, status = 200): Response {
	return new Response(JSON.stringify(value), {
		status,
		headers: { "Content-Type": "application/json", "Cache-Control": "no-store" },
	});
}

function refusal(status: number, code: string, message: string): Response {
	return json({ error: code, message }, status);
}

function seconds(): number {
	return Math.floor(Date.now() / 1000);
}

function local(url: URL): boolean {
	return (
		url.hostname === "localhost" ||
		url.hostname === "127.0.0.1" ||
		url.hostname === "[::1]" ||
		url.hostname.endsWith(".localhost")
	);
}

function testing(url: URL): boolean {
	return env.TEST_PROVIDER === "on" && local(url);
}

function address(request: Request): string {
	return request.headers.get("CF-Connecting-IP") ?? "127.0.0.1";
}

function place(request: Request): string | null {
	const cf = request.cf as { city?: string; country?: string } | undefined;
	const parts = [cf?.city, cf?.country].filter(
		(p): p is string => typeof p === "string" && p.length > 0,
	);
	return parts.length ? parts.join(", ") : null;
}

async function seen(hash: string, expires: number): Promise<boolean> {
	const now = seconds();
	const [, inserted] = await env.DB.batch([
		env.DB.prepare("DELETE FROM seen_signatures WHERE expires < ?").bind(now),
		env.DB.prepare(
			"INSERT INTO seen_signatures (hash, expires) VALUES (?, ?) ON CONFLICT(hash) DO NOTHING",
		).bind(hash, expires),
	]);
	return inserted.meta.changes === 1;
}

async function limited(key: string): Promise<boolean> {
	const { success } = await env.LIMIT.limit({ key });
	return !success;
}

function parse(body: string): unknown {
	try {
		return JSON.parse(body || "null");
	} catch {
		throw new Refused(400, "bad_request", "the body isn't JSON");
	}
}

type Signed = { key: string; body: unknown; account: string | null };

async function signed(request: Request, onAccount: boolean): Promise<Signed | Response> {
	const result = await check(request, seconds(), seen);
	if (failed(result)) {
		return refusal(result.status, result.code, result.message);
	}
	if (await limited(`key:${result.key}`)) {
		return refusal(429, "slow_down", "too many requests from this device: wait a minute");
	}
	const account = await accounts.accountOf(env.DB, result.key);
	if (onAccount && !account) {
		return refusal(
			403,
			"signed_out",
			"this device isn't on a Kanna Cloud account: kanna cloud join",
		);
	}
	return { key: result.key, body: parse(result.body), account };
}

async function identify(
	url: URL,
	body: {
		provider?: unknown;
		token?: unknown;
		random?: unknown;
		code?: unknown;
		verifier?: unknown;
	},
	key: string,
	phone: boolean,
): Promise<{ identity: Identity; proof: proofs.Proof }> {
	const now = seconds();
	switch (body.provider) {
		case "apple": {
			if (
				typeof body.token !== "string" ||
				typeof body.random !== "string" ||
				body.random.length < 16
			) {
				throw new Refused(
					400,
					"bad_request",
					"signing in with Apple needs its token and the nonce's random value",
				);
			}
			const audiences = env.APPLE_AUDIENCES.split(",").filter(Boolean);
			const identity = await verifyAppleToken(
				body.token,
				audiences,
				await appleNonce(key, body.random),
				now,
				fetchAppleKeys,
			);
			return { identity, proof: { provider: "apple", token: body.token, random: body.random } };
		}
		case "test": {
			if (!testing(url) || typeof body.token !== "string") {
				throw new Refused(400, "no_provider", "there's no test sign-in here");
			}
			const identity = testIdentity(body.token);
			const given =
				typeof body.random === "string" && body.random.length >= 16 ? body.random : null;
			return {
				identity,
				proof: await proofs.testProof(env.DB, identity.subject, key, phone, given, now),
			};
		}
		default:
			throw new Refused(400, "no_provider", "provider is apple");
	}
}

async function api(request: Request, url: URL): Promise<Response> {
	const now = seconds();
	const path = url.pathname;
	if (path === "/v1/relay/admit" && request.method === "POST") {
		const token = (request.headers.get("Authorization") ?? "").replace(/^Bearer /, "");
		if (!env.RELAY_TOKEN || !same(token, env.RELAY_TOKEN)) {
			return new Response("false", { status: 401 });
		}
		const key = (request.headers.get("X-Iroh-Endpoint-Id") ?? "").toLowerCase();
		const admit = /^[0-9a-f]{64}$/.test(key) && (await accounts.admitted(env.DB, key, now));
		return new Response(admit ? "true" : "false", { status: admit ? 200 : 403 });
	}
	if (path === "/v1/signin" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const device = accounts.newDevice(who.body, who.key);
		const { identity, proof } = await identify(
			url,
			who.body as object,
			who.key,
			device.kind === "phone",
		);
		const account = await accounts.join(env.DB, identity, device, now, proof);
		return json({ account, identity: accounts.label(identity) });
	}
	if (path === "/v1/link" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const device = accounts.newDevice(who.body, who.key);
		if (who.account) {
			return refusal(409, "joined", "this device is already on a Kanna Cloud account");
		}
		const asked = who.body as { app?: unknown; callback?: unknown };
		const app = asked.app !== true ? null : asked.callback === "https" ? "https" : "scheme";
		const opened = await links.open(env.DB, device, place(request), now, app);
		if (opened.ticket) {
			return json({
				start: `${url.origin}/link/app?ticket=${opened.ticket}`,
				callback: app === "https" ? `${url.origin}${APP_RETURN}` : APP_CALLBACK,
				expires: opened.expires,
			});
		}
		return json({ code: opened.code, url: `${url.origin}/link`, expires: opened.expires });
	}
	if (path === "/v1/link/finish" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const proof = (who.body as { proof?: unknown }).proof;
		const link = await links.byKey(env.DB, who.key);
		if (!link || link.expires < now || !link.ticket) {
			return refusal(410, "expired", "the sign-in has expired: start it again");
		}
		if (
			typeof proof !== "string" ||
			!link.signed_in ||
			!link.proof ||
			!same(await sha256(proof), link.proof)
		) {
			return refusal(403, "not_signed_in", "this sign-in hasn't finished in the browser");
		}
		const account = await joinFrom(link);
		if (!account) {
			return refusal(409, "moved", "the sign-in started again elsewhere: start it again");
		}
		await links.close(env.DB, who.key);
		return json({ status: "joined", account });
	}
	if (path === "/v1/link/poll" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const link = await links.byKey(env.DB, who.key);
		if (link?.account && who.account === link.account) {
			await links.close(env.DB, who.key);
			return json({ status: "joined", account: link.account });
		}
		if (!link || link.expires < now) {
			return refusal(410, "expired", "the code has expired: kanna cloud join again");
		}
		return json({ status: "pending", expires: link.expires });
	}
	if (path === "/v1/link/cancel" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const cancelled = await links.cancel(env.DB, who.key);
		return json({ status: cancelled && !who.account ? "cancelled" : "joined" });
	}
	if (path === "/v1/account" && request.method === "GET") {
		const who = await signed(request, true);
		if (who instanceof Response) {
			return who;
		}
		return json({
			account: who.account,
			me: who.key,
			identities: await accounts.identities(env.DB, who.account!),
			passkeys: await accounts.passkeys(env.DB, who.account!),
			devices: await accounts.devices(env.DB, who.account!),
			removals: await accounts.removals(env.DB, who.account!),
			relay: env.RELAY_URL || null,
		});
	}
	if (path === "/v1/where" && request.method === "POST") {
		const who = await signed(request, true);
		if (who instanceof Response) {
			return who;
		}
		const at = accounts.where(who.body);
		const claims = apps.claims((who.body as { apps?: unknown } | null)?.apps);
		await accounts.report(env.DB, who.key, at, now);
		const refused = await apps.register(env.DB, who.key, who.account!, claims, now);
		const devices = await accounts.devices(env.DB, who.account!);
		return json({
			account: who.account,
			me: devices.find((d) => d.key === who.key) ?? null,
			identities: await accounts.identities(env.DB, who.account!),
			passkeys: await accounts.passkeys(env.DB, who.account!),
			devices: devices.filter((d) => d.key !== who.key),
			removals: await accounts.removals(env.DB, who.account!),
			relay: env.RELAY_URL || null,
			apps_refused: refused,
		});
	}
	if (path === "/v1/passkey/begin" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const phone = (who.body as { kind?: unknown } | null)?.kind === "phone";
		const issued = await passkeys.issue(env.DB, who.key, "get", phone, now);
		return json({ rpId: url.hostname, ...issued });
	}
	if (path === "/v1/passkey/finish" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const device = accounts.newDevice(who.body, who.key);
		const { identity, proof } = await passkeys.signIn(
			env.DB,
			who.key,
			(who.body as { r?: unknown }).r,
			assertionOf(who.body),
			passkeys.relying(url),
			now,
		);
		const account = await accounts.join(env.DB, identity, device, now, proof);
		return json({ account, identity: accounts.label(identity) });
	}
	if (path === "/v1/passkey/new" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const asked = (who.body ?? {}) as { app?: unknown; callback?: unknown; kind?: unknown };
		const begun = await passkeys.begin(env.DB, who.key, asked.kind === "phone", who.account, now);
		const https = asked.callback === "https";
		return json({
			rpId: url.hostname,
			...begun,
			...(asked.app === true
				? {
						start: `${url.origin}/link/passkey/add?r=${begun.r}${https ? "&back=https" : ""}`,
						callback: https ? `${url.origin}${APP_RETURN}` : APP_CALLBACK,
					}
				: {}),
		});
	}
	if (path === "/v1/passkey/add" && request.method === "POST") {
		const who = await signed(request, false);
		if (who instanceof Response) {
			return who;
		}
		const added = await passkeys.add(
			env.DB,
			who.key,
			who.account,
			who.body as object,
			registrationOf(who.body),
			passkeys.relying(url),
			now,
		);
		return json(added);
	}
	if (path === "/v1/passkey/remove" && request.method === "POST") {
		const who = await signed(request, true);
		if (who instanceof Response) {
			return who;
		}
		await passkeys.remove(env.DB, who.key, who.account!, who.body as object, now);
		return json({ removed: (who.body as { credential: string }).credential });
	}
	const removing = path.match(/^\/v1\/devices\/([0-9a-f]{64})$/);
	if (removing && request.method === "DELETE") {
		const who = await signed(request, true);
		if (who instanceof Response) {
			return who;
		}
		const removal =
			removing[1] === who.key
				? null
				: proofs.removal((who.body as { removal?: unknown } | null)?.removal, who.key, removing[1]);
		if (!(await accounts.remove(env.DB, who.account!, removing[1], removal, now))) {
			return refusal(404, "no_device", "no such device on this account");
		}
		return json({ removed: removing[1] });
	}
	if (path === "/v1/test/keys" && request.method === "GET" && testing(url)) {
		return json(await proofs.testKeys(env.DB));
	}
	return refusal(404, "not_found", "no such request");
}

async function form(request: Request): Promise<URLSearchParams> {
	return new URLSearchParams(await request.text());
}

const COOKIE = "kanna_link";
const APP_CALLBACK = "kanna-cloud";
const APP_RETURN = "/link/back";
const APPLE_TEAM = "EA4J68749Z";
const APPS = [
	"build.kanna.app",
	"build.kanna.app.staging",
	"build.kanna.app.dev",
	"dev.kanna.app",
	"dev.kanna.app.staging",
];

function cookie(request: Request): string | null {
	for (const part of (request.headers.get("Cookie") ?? "").split(";")) {
		const [name, ...value] = part.trim().split("=");
		if (name === COOKIE) {
			return value.join("=");
		}
	}
	return null;
}

function expired(): Response {
	return pages.problem(
		"The code has expired",
		"Run kanna cloud join on the device again for a new code.",
		410,
	);
}

async function owned(request: Request, state: string): Promise<links.Link | Response> {
	const link = await links.byState(env.DB, state, seconds());
	if (!link) {
		return expired();
	}
	const secret = cookie(request);
	if (!link.browser || !secret || !same(await sha256(secret), link.browser)) {
		return pages.problem(
			"Open this in your own browser",
			"Signing in to add a device works only in the browser where its code was typed. Type the code here to start again.",
			403,
		);
	}
	return link;
}

function movedAway(): Response {
	return pages.problem(
		"The code was typed again",
		"Its code was typed again, maybe in another browser, so this sign-in no longer counts. Type the code here to start again.",
		409,
	);
}

async function finishSignIn(
	link: links.Link,
	identity: Identity,
	signed: proofs.Proof,
	url: URL,
): Promise<Response> {
	const proof = link.ticket ? random(32) : null;
	const record = { ...identity, proof: signed };
	if (!(await links.signedIn(env.DB, link, record, proof && (await sha256(proof))))) {
		return movedAway();
	}
	if (proof) {
		const back =
			link.callback === "https"
				? `${url.origin}${APP_RETURN}?proof=${proof}`
				: `${APP_CALLBACK}://joined?proof=${proof}`;
		return new Response(null, { status: 303, headers: { Location: back } });
	}
	return Response.redirect(`${url.origin}/link/confirm?state=${link.state}`, 303);
}

async function joinFrom(link: links.Link): Promise<string | null> {
	if (!(await links.claim(env.DB, link))) {
		return null;
	}
	let account: string;
	try {
		const record = JSON.parse(link.signed_in!) as Identity & { proof?: proofs.Proof };
		account = await accounts.join(
			env.DB,
			{ provider: record.provider, subject: record.subject, email: record.email },
			{ key: link.key, name: link.name, kind: link.kind },
			seconds(),
			record.proof ?? null,
		);
	} catch (error) {
		await links.release(env.DB, link);
		throw error;
	}
	await links.confirmed(env.DB, link, account);
	return account;
}

async function browser(request: Request, url: URL, ctx: Ctx): Promise<Response> {
	const now = seconds();
	const path = url.pathname;
	const providers = {
		apple: !!env.APPLE_SERVICES_ID,
		test: testing(url),
	};
	if (path === "/link" && request.method === "GET") {
		return pages.enterCode(url.searchParams.get("code") ?? "", null);
	}
	if (path === "/link" && request.method === "POST") {
		const remote = ctx.exports.Remote.getByName(remoteOf(address(request)));
		const locked = await remote.lockedUntil(now);
		if (locked) {
			return pages.problem(
				"Too many wrong codes",
				`This network has typed too many wrong codes. Try again in ${Math.ceil((locked - now) / 60)} minutes.`,
				429,
			);
		}
		const code = (await form(request)).get("code") ?? "";
		const link = await links.byCode(env.DB, code, now);
		if (!link) {
			const until = await remote.wrong(now);
			if (until) {
				return pages.problem(
					"Too many wrong codes",
					`This network has typed too many wrong codes. Try again in ${Math.ceil((until - now) / 60)} minutes.`,
					429,
				);
			}
			return pages.enterCode(
				code,
				"That code isn't right, or it has expired. Check the device for its code.",
			);
		}
		const secret = random(32);
		await links.bindBrowser(env.DB, link.state, await sha256(secret));
		const response = pages.chooseSignIn(link, now, providers);
		const secure = url.protocol === "https:" ? "; Secure" : "";
		response.headers.append(
			"Set-Cookie",
			`${COOKIE}=${secret}; Path=/link; HttpOnly; SameSite=Lax; Max-Age=${links.LINK_SECONDS}${secure}`,
		);
		return response;
	}
	if (path === "/link/app" && request.method === "GET") {
		const link = await links.byTicket(env.DB, url.searchParams.get("ticket") ?? "", now);
		if (!link) {
			return pages.problem("This sign-in has expired", "Go back to Kanna and sign in again.", 410);
		}
		const secret = random(32);
		await links.bindBrowser(env.DB, link.state, await sha256(secret));
		const chosen = url.searchParams.get("with");
		const response =
			(chosen === "apple" && providers.apple) || chosen === "passkey"
				? new Response(null, {
						status: 302,
						headers: { Location: `${url.origin}/link/${chosen}?state=${link.state}` },
					})
				: pages.signInFromApp(link, providers);
		const secure = url.protocol === "https:" ? "; Secure" : "";
		response.headers.append(
			"Set-Cookie",
			`${COOKIE}=${secret}; Path=/link; HttpOnly; SameSite=Lax; Max-Age=${links.LINK_SECONDS}${secure}`,
		);
		return response;
	}
	if (path === APP_RETURN && request.method === "GET") {
		return pages.problem(
			"Open this in Kanna",
			"This page finishes a sign-in Kanna started, and only Kanna can use it. If you didn't just sign in from Kanna, close it.",
			400,
		);
	}
	if (path === "/link/test" && request.method === "POST" && providers.test) {
		const given = await form(request);
		const link = await owned(request, given.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const identity = testIdentity(given.get("name") ?? "");
		const proof = await proofs.testProof(
			env.DB,
			identity.subject,
			link.key,
			link.kind === "phone",
			link.browser!,
			now,
		);
		return finishSignIn(link, identity, proof, url);
	}
	if (path === "/link/apple" && request.method === "GET" && providers.apple) {
		const link = await owned(request, url.searchParams.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const to = new URL("https://appleid.apple.com/auth/authorize");
		to.search = new URLSearchParams({
			client_id: env.APPLE_SERVICES_ID,
			redirect_uri: `${url.origin}/link/apple`,
			response_type: "code id_token",
			response_mode: "form_post",
			state: link.state,
			nonce: await appleNonce(link.key, link.browser!),
		}).toString();
		return Response.redirect(to.toString(), 302);
	}
	if (path === "/link/apple" && request.method === "POST" && providers.apple) {
		const given = await form(request);
		return pages.appleContinue(given.get("state") ?? "", given.get("id_token") ?? "");
	}
	if (path === "/link/apple/done" && request.method === "POST" && providers.apple) {
		const given = await form(request);
		const link = await owned(request, given.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const token = given.get("id_token") ?? "";
		const identity = await verifyAppleToken(
			token,
			[env.APPLE_SERVICES_ID],
			await appleNonce(link.key, link.browser!),
			now,
			fetchAppleKeys,
		);
		return finishSignIn(link, identity, { provider: "apple", token, random: link.browser! }, url);
	}
	if (path === "/link/passkey" && request.method === "GET") {
		const link = await owned(request, url.searchParams.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const issued = await passkeys.issue(env.DB, link.key, "get", link.kind === "phone", now);
		return pages.passkey(
			{ mode: "get", state: link.state, rp: url.hostname, ...issued },
			link.name,
		);
	}
	if (path === "/link/passkey" && request.method === "POST") {
		const given = await form(request);
		const link = await owned(request, given.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const { identity, proof } = await passkeys.signIn(
			env.DB,
			link.key,
			given.get("r"),
			assertionOf(Object.fromEntries(given)),
			passkeys.relying(url),
			now,
		);
		return finishSignIn(link, identity, proof, url);
	}
	if (path === "/link/passkey/new" && request.method === "GET") {
		const link = await owned(request, url.searchParams.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		const begun = await passkeys.begin(env.DB, link.key, link.kind === "phone", null, now);
		return pages.passkey(
			{ mode: "create", state: link.state, rp: url.hostname, ...begun },
			link.name,
		);
	}
	if (path === "/link/passkey/add" && request.method === "GET") {
		const challenge = await passkeys.pending(
			env.DB,
			url.searchParams.get("r") ?? "",
			"create",
			now,
		);
		if (!challenge) {
			return pages.problem("This has expired", "Go back to Kanna and add the passkey again.", 410);
		}
		return pages.passkey(
			{
				mode: "create",
				action: "/link/passkey/add",
				state: "",
				rp: url.hostname,
				r: challenge.r,
				challenge: await passkeys.challengeOf(challenge),
				handle: challenge.handle ?? "",
				back: url.searchParams.get("back") === "https" ? "https" : undefined,
			},
			"your account",
		);
	}
	if (path === "/link/passkey/add" && request.method === "POST") {
		const given = await form(request);
		const challenge = await passkeys.pending(env.DB, given.get("r") ?? "", "create", now);
		if (!challenge) {
			return pages.problem("This has expired", "Go back to Kanna and add the passkey again.", 410);
		}
		const registration = registrationOf(Object.fromEntries(given));
		const created = await passkeys.made(challenge, registration, passkeys.relying(url));
		const issued = await passkeys.issue(env.DB, challenge.key, "get", challenge.phone === 1, now);
		return pages.passkey(
			{
				mode: "get",
				action: "/link/passkey/added",
				state: "",
				rp: url.hostname,
				...issued,
				allow: created.credential,
				back: given.get("back") === "https" ? "https" : undefined,
				carry: {
					made_r: challenge.r,
					made_at: String(challenge.at),
					made_clientDataJSON: registration.clientDataJSON,
					made_attestationObject: registration.attestationObject,
				},
			},
			"your account",
		);
	}
	if (path === "/link/passkey/added" && request.method === "POST") {
		const given = await form(request);
		const back = new URLSearchParams({
			r: given.get("made_r") ?? "",
			at: given.get("made_at") ?? "",
			clientDataJSON: given.get("made_clientDataJSON") ?? "",
			attestationObject: given.get("made_attestationObject") ?? "",
			link_r: given.get("r") ?? "",
			link_credential: given.get("credential") ?? "",
			link_clientDataJSON: given.get("clientDataJSON") ?? "",
			link_authenticatorData: given.get("authenticatorData") ?? "",
			link_signature: given.get("signature") ?? "",
		});
		const to =
			given.get("back") === "https"
				? `${url.origin}${APP_RETURN}?${back.toString()}`
				: `${APP_CALLBACK}://passkey?${back.toString()}`;
		return new Response(null, { status: 303, headers: { Location: to } });
	}
	if (path === "/link/passkey/made" && request.method === "POST") {
		const given = await form(request);
		const link = await owned(request, given.get("state") ?? "");
		if (link instanceof Response) {
			return link;
		}
		await passkeys.add(
			env.DB,
			link.key,
			null,
			{ r: given.get("r"), name: `Made for ${link.name}` },
			registrationOf(Object.fromEntries(given)),
			passkeys.relying(url),
			now,
		);
		return Response.redirect(`${url.origin}/link/passkey?state=${link.state}`, 303);
	}
	if (path === "/link/confirm") {
		const state =
			request.method === "POST"
				? ((await form(request)).get("state") ?? "")
				: (url.searchParams.get("state") ?? "");
		const link = await owned(request, state);
		if (link instanceof Response) {
			return link;
		}
		if (link.ticket) {
			return pages.problem("Finish in Kanna", "This sign-in finishes in the Kanna app.", 409);
		}
		if (!link.signed_in) {
			return pages.chooseSignIn(link, now, providers);
		}
		const identity = JSON.parse(link.signed_in) as Identity;
		if (request.method !== "POST") {
			return pages.confirm(
				link,
				identity.provider === "passkey" ? "your passkey" : accounts.label(identity),
				now,
			);
		}
		if (!(await joinFrom(link))) {
			return movedAway();
		}
		return pages.done(link);
	}
	return pages.problem("Not found", "There's no such page.", 404);
}

const worker: { fetch(request: Request, env: unknown, ctx: Ctx): Promise<Response> } = {
	async fetch(request: Request, _env: unknown, ctx: Ctx): Promise<Response> {
		const url = new URL(request.url);
		try {
			if (url.pathname.startsWith("/v1/")) {
				return await api(request, url);
			}
			if (url.pathname === "/link" || url.pathname.startsWith("/link/")) {
				if (await limited(`ip:${remoteOf(address(request))}`)) {
					return pages.problem(
						"Slow down",
						"Too many requests from this network: wait a minute.",
						429,
					);
				}
				return await browser(request, url, ctx);
			}
			if (url.pathname === "/.well-known/apple-app-site-association") {
				return json({
					webcredentials: { apps: APPS.map((app) => `${APPLE_TEAM}.${app}`) },
				});
			}
			if (url.pathname === "/") {
				return json({ service: "kanna-cloud", link: `${url.origin}/link` });
			}
			return refusal(404, "not_found", "no such request");
		} catch (error) {
			if (error instanceof Refused) {
				return url.pathname.startsWith("/v1/")
					? refusal(error.status, error.code, error.message)
					: pages.problem("Can't sign in", error.message, error.status);
			}
			throw error;
		}
	},
};

export default worker;
