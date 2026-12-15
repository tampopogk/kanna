import { describe, expect, it } from "vite-plus/test";
import { base64url, sha256, unbase64url, utf8 } from "../src/bytes.ts";
import { APPLE_ISSUER, appleNonce, verifyAppleToken } from "../src/identity.ts";
import { env } from "cloudflare:workers";
import * as links from "../src/links.ts";
import { normal } from "../src/links.ts";
import { remoteOf, WRONG_LIMIT } from "../src/remote.ts";
import { message, sign } from "../src/sign.ts";
import vectors from "./vectors.json";
import { browse, Browser, Device, now, secretFromSeed, send } from "./device.ts";

describe("signing requests", () => {
	it("matches the shared test vector byte for byte", async () => {
		const text = message(
			vectors.method,
			vectors.path,
			vectors.time,
			vectors.nonce,
			await sha256(vectors.body),
		);
		expect(text).toBe(vectors.message);
		const secret = await secretFromSeed(vectors.seed);
		expect(
			await sign(
				secret,
				vectors.method,
				vectors.path,
				Number(vectors.time),
				vectors.nonce,
				vectors.body,
			),
		).toBe(vectors.signature);
	});

	it("refuses an unsigned request, a bad signature, a stale time and a replay", async () => {
		const mac = await Device.make("Studio");
		const unsigned = await send(new Request("http://localhost/v1/account"));
		expect([unsigned.status, ((await unsigned.json()) as { error: string }).error]).toEqual([
			401,
			"unsigned",
		]);

		const stale = await mac.call("POST", "/v1/link", mac.about(), { time: now() - 600 });
		expect([stale.status, stale.body.error]).toEqual([401, "clock"]);

		const request = await mac.request("POST", "/v1/link", mac.about());
		const forged = new Request(request.url, {
			method: "POST",
			headers: request.headers,
			body: JSON.stringify({ ...mac.about(), name: "Other" }),
		});
		const bad = await send(forged);
		expect([bad.status, ((await bad.json()) as { error: string }).error]).toEqual([
			401,
			"bad_signature",
		]);

		const first = await send(request.clone());
		expect(first.status).toBe(200);
		const again = await send(request);
		expect([again.status, ((await again.json()) as { error: string }).error]).toEqual([
			401,
			"replayed",
		]);
	});

	it("refuses a body naming another key than the one that signed it", async () => {
		const mac = await Device.make("Studio");
		const other = await Device.make("Other");
		const reply = await mac.call("POST", "/v1/link", other.about());
		expect([reply.status, reply.body.error]).toEqual([400, "bad_request"]);
	});
});

describe("accounts", () => {
	it("signing in with one identity on two devices puts both on one account", async () => {
		const studio = await Device.make("Studio");
		const laptop = await Device.make("MacBook");
		const first = await studio.signIn("alice");
		const second = await laptop.signIn("alice");
		expect(first.status).toBe(200);
		expect(second.body.account).toBe(first.body.account);
		expect(first.body.identity).toBe("test:alice");

		const account = await studio.call("GET", "/v1/account");
		expect(account.body.identities).toEqual(["test:alice"]);
		expect(account.body.devices.map((d: { name: string }) => d.name)).toEqual([
			"Studio",
			"MacBook",
		]);
		expect(account.body.devices[1].approved_by).toBe("test:alice");
	});

	it("keeps different identities' devices apart", async () => {
		const a = await Device.make("A");
		const b = await Device.make("B");
		await a.signIn("carol");
		await b.signIn("dave");
		const seen = await a.call("GET", "/v1/account");
		expect(seen.body.devices.map((d: { key: string }) => d.key)).toEqual([a.key]);
		const moved = await a.signIn("dave");
		expect([moved.status, moved.body.error]).toEqual([409, "other_account"]);
	});

	it("has no test sign-in away from localhost", async () => {
		const mac = await Device.make("Studio");
		const reply = await mac.signIn("mallory", { origin: "https://cloud.kanna.build" });
		expect([reply.status, reply.body.error]).toEqual([400, "no_provider"]);
	});

	it("answers a signed-out device's account request with signed_out", async () => {
		const mac = await Device.make("Studio");
		const reply = await mac.call("GET", "/v1/account");
		expect([reply.status, reply.body.error]).toEqual([403, "signed_out"]);
	});

	it("tells each device where the others are, and a removed device leaves", async () => {
		const studio = await Device.make("Studio");
		const phone = await Device.make("iPhone", "phone");
		await studio.signIn("erin");
		await phone.signIn("erin");
		await studio.call("POST", "/v1/where", {
			relay: "https://relay.kanna.build:8445/",
			addrs: ["192.0.2.4:7000"],
			apps: [],
		});
		const seen = await phone.call("POST", "/v1/where", { relay: null, addrs: [] });
		expect(seen.body.devices).toHaveLength(1);
		expect(seen.body.devices[0]).toMatchObject({
			key: studio.key,
			relay: "https://relay.kanna.build:8445/",
			addrs: ["192.0.2.4:7000"],
		});

		const unsigned = await studio.call("DELETE", `/v1/devices/${phone.key}`);
		expect([unsigned.status, unsigned.body.error]).toEqual([400, "bad_request"]);
		const removal = await studio.removal(phone.key, 1234);
		const removed = await studio.call("DELETE", `/v1/devices/${phone.key}`, { removal });
		expect(removed.status).toBe(200);
		const gone = await phone.call("GET", "/v1/account");
		expect(gone.body.error).toBe("signed_out");
		const kept = await studio.call("POST", "/v1/where", { relay: null, addrs: [] });
		expect(kept.body.removals).toEqual([removal]);
		expect(kept.body.me.key).toBe(studio.key);
	});

	it("refuses a removal signed by another device or for another key", async () => {
		const studio = await Device.make("Studio");
		const laptop = await Device.make("MacBook");
		await studio.signIn("gina");
		await laptop.signIn("gina");
		const theirs = await laptop.removal(laptop.key, 1);
		const borrowed = await studio.call("DELETE", `/v1/devices/${laptop.key}`, { removal: theirs });
		expect(borrowed.status).toBe(400);
		const other = await studio.removal(studio.key, 1);
		const wrong = await studio.call("DELETE", `/v1/devices/${laptop.key}`, { removal: other });
		expect(wrong.status).toBe(400);
		const left = await laptop.call("DELETE", `/v1/devices/${laptop.key}`);
		expect(left.status).toBe(200);
	});

	it("keeps each device's proof, Apple's or the test issuer's token made for its own key", async () => {
		const studio = await Device.make("Studio");
		const phone = await Device.make("iPhone", "phone");
		await studio.signIn("hana");
		await phone.signIn("hana");
		const account = await studio.call("GET", "/v1/account");
		const keys = (await send(new Request("http://localhost/v1/test/keys"))).json() as Promise<{
			keys: (JsonWebKey & { kid: string })[];
		}>;
		const published = (await keys).keys;
		for (const device of account.body.devices as {
			key: string;
			kind: string;
			proof: { provider: string; token: string; random: string };
		}[]) {
			expect(device.proof.provider).toBe("test");
			const [head, body, sig] = device.proof.token.split(".");
			const claims = JSON.parse(new TextDecoder().decode(unbase64url(body)!));
			const header = JSON.parse(new TextDecoder().decode(unbase64url(head)!));
			expect(claims).toMatchObject({
				iss: "https://kanna.test",
				aud: device.kind === "phone" ? "kanna.test.phone" : "kanna.test",
				sub: "hana",
				nonce: await appleNonce(device.key, device.proof.random),
			});
			const jwk = published.find((k) => k.kid === header.kid)!;
			const key = await crypto.subtle.importKey(
				"jwk",
				{ kty: jwk.kty, n: jwk.n, e: jwk.e },
				{ name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
				false,
				["verify"],
			);
			expect(
				await crypto.subtle.verify(
					"RSASSA-PKCS1-v1_5",
					key,
					unbase64url(sig)!,
					utf8(`${head}.${body}`),
				),
			).toBe(true);
		}
		const away = await send(new Request("https://cloud.kanna.build/v1/test/keys"));
		expect(away.status).toBe(404);
	});
});

describe("signing in from the app", () => {
	it("goes straight to the chosen sign-in, then joins when the device brings back the proof the browser was given", async () => {
		const phone = await Device.make("Jerome's iPhone", "phone");
		const opened = await phone.call("POST", "/v1/link", { ...phone.about(), app: true });
		expect(opened.status).toBe(200);
		expect(opened.body.code).toBeUndefined();
		expect(opened.body.callback).toBe("kanna-cloud");
		const start = new URL(opened.body.start);
		expect(start.pathname).toBe("/link/app");

		const mine = new Browser();
		const straight = await mine.go("GET", `${start.pathname}${start.search}&with=apple`);
		expect(straight.status).toBe(302);
		expect(straight.headers.get("Location")).toMatch(/\/link\/apple\?state=[0-9a-f]{64}$/);

		const chooser = await mine.go("GET", `${start.pathname}${start.search}`);
		const page = await chooser.text();
		expect(page).toContain("Sign in to Kanna Cloud");
		expect(page).not.toContain("Is this your device?");
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];

		const signedIn = await mine.go("POST", "/link/test", { state, name: "app" });
		expect(signedIn.status).toBe(303);
		const back = new URL(signedIn.headers.get("Location")!);
		expect(back.protocol).toBe("kanna-cloud:");
		const proof = back.searchParams.get("proof")!;
		expect((await mine.go("POST", "/link/confirm", { state })).status).toBe(409);

		const wrong = await phone.call("POST", "/v1/link/finish", { proof: "0".repeat(64) });
		expect([wrong.status, wrong.body.error]).toEqual([403, "not_signed_in"]);
		const other = await Device.make("someone else", "linux");
		const stolen = await other.call("POST", "/v1/link/finish", { proof });
		expect(stolen.status).toBe(410);

		const finished = await phone.call("POST", "/v1/link/finish", { proof });
		expect(finished.body).toMatchObject({ status: "joined" });
		const account = await phone.call("GET", "/v1/account");
		expect(account.body.identities).toEqual(["test:app"]);
		expect((await phone.call("POST", "/v1/link/finish", { proof })).status).toBe(410);
	});

	it("hands the phone its proof on Kanna's own https address, which Apple ties to Kanna's apps", async () => {
		const phone = await Device.make("phone on https", "phone");
		const opened = await phone.call("POST", "/v1/link", {
			...phone.about(),
			app: true,
			callback: "https",
		});
		expect(opened.body.callback).toBe("http://localhost/link/back");
		const start = new URL(opened.body.start);
		const mine = new Browser("198.51.100.31");
		const page = await (await mine.go("GET", `${start.pathname}${start.search}`)).text();
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];
		const signedIn = await mine.go("POST", "/link/test", { state, name: "https" });
		const back = new URL(signedIn.headers.get("Location")!);
		expect(`${back.origin}${back.pathname}`).toBe("http://localhost/link/back");
		expect((await mine.go("GET", `${back.pathname}${back.search}`)).status).toBe(400);
		const finished = await phone.call("POST", "/v1/link/finish", {
			proof: back.searchParams.get("proof"),
		});
		expect(finished.body).toMatchObject({ status: "joined" });

		const association = await browse("GET", "/.well-known/apple-app-site-association");
		expect(association.headers.get("Content-Type")).toBe("application/json");
		expect(await association.json()).toEqual({
			webcredentials: {
				apps: [
					"EA4J68749Z.build.kanna.app",
					"EA4J68749Z.build.kanna.app.staging",
					"EA4J68749Z.build.kanna.app.dev",
					"EA4J68749Z.dev.kanna.app",
					"EA4J68749Z.dev.kanna.app.staging",
				],
			},
		});
	});

	it("can't be entered by its code, and a start link someone sends you joins nothing", async () => {
		const theirs = await Device.make("their phone", "phone");
		const opened = await theirs.call("POST", "/v1/link", { ...theirs.about(), app: true });
		const row = (await links.byKey(env.DB, theirs.key))!;
		expect(await links.byCode(env.DB, row.code, now())).toBeNull();

		const start = new URL(opened.body.start);
		const you = new Browser("198.51.100.30");
		const page = await (await you.go("GET", `${start.pathname}${start.search}`)).text();
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];
		await you.go("POST", "/link/test", { state, name: "victim3" });
		expect((await you.go("POST", "/link/confirm", { state })).status).toBe(409);
		expect((await theirs.call("POST", "/v1/link/poll")).body.status).toBe("pending");
		const guessed = await theirs.call("POST", "/v1/link/finish", { proof: "f".repeat(64) });
		expect(guessed.status).toBe(403);
	});
});

describe("linking a machine with no app", () => {
	it("a cancelled code joins nothing", async () => {
		const mac = await Device.make("cancelled mac", "mac");
		const code = (await mac.call("POST", "/v1/link", mac.about())).body.code;
		expect(await links.byCode(env.DB, code, now())).not.toBeNull();
		expect((await mac.call("POST", "/v1/link/cancel")).body.status).toBe("cancelled");
		expect(await links.byCode(env.DB, code, now())).toBeNull();
		expect((await mac.call("POST", "/v1/link/poll")).status).toBe(410);
	});

	it("a code being confirmed isn't cancelled from under the join", async () => {
		const mac = await Device.make("confirming mac", "mac");
		await mac.call("POST", "/v1/link", mac.about());
		await env.DB.prepare("UPDATE links SET account = 'claiming' WHERE key = ?").bind(mac.key).run();
		expect((await mac.call("POST", "/v1/link/cancel")).body.status).toBe("joined");
		expect(await links.byKey(env.DB, mac.key)).not.toBeNull();
	});

	it("joins once its code is confirmed in a browser that showed the device", async () => {
		const owner = await Device.make("Studio");
		await owner.signIn("frank");
		const linux = await Device.make("r720-1", "linux");
		const opened = await linux.call("POST", "/v1/link", linux.about());
		expect(opened.status).toBe(200);
		expect(opened.body.code).toMatch(/^[BCDFGHJKLMNPQRSTVWXZ]{4}-[BCDFGHJKLMNPQRSTVWXZ]{4}$/);
		expect(opened.body.url).toBe("http://localhost/link");
		expect((await linux.call("POST", "/v1/link/poll")).body.status).toBe("pending");

		const mine = new Browser();
		const blank = await (await mine.go("GET", "/link")).text();
		expect(blank).toContain("Type the code the device shows");
		const filled = await (await mine.go("GET", `/link?code=${opened.body.code}`)).text();
		expect(filled).toContain(`value="${opened.body.code}"`);
		expect(filled).toContain("Check this is the code your device shows");
		expect(filled).not.toContain("Type the code");
		const shown = await mine.go("POST", "/link", {
			code: opened.body.code.toLowerCase().replace("-", " "),
		});
		const page = await shown.text();
		expect(shown.status).toBe(200);
		expect(page).toContain("r720-1");
		expect(page).toContain("Linux machine");
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];

		const signedIn = await mine.go("POST", "/link/test", { state, name: "frank" });
		expect(signedIn.status).toBe(303);
		expect(signedIn.headers.get("Location")).toBe(`http://localhost/link/confirm?state=${state}`);
		const asked = await (await mine.go("GET", `/link/confirm?state=${state}`)).text();
		expect(asked).toContain("Signed in as <strong>test:frank</strong>");
		expect((await linux.call("POST", "/v1/link/poll")).body.status).toBe("pending");

		const done = await mine.go("POST", "/link/confirm", { state });
		expect(await done.text()).toContain("is on your Kanna Cloud account");
		const polled = await linux.call("POST", "/v1/link/poll");
		expect(polled.body).toMatchObject({ status: "joined" });
		const account = await owner.call("GET", "/v1/account");
		expect(account.body.devices.map((d: { name: string }) => d.name)).toEqual(["Studio", "r720-1"]);
		const proof = account.body.devices[1].proof;
		const claims = JSON.parse(new TextDecoder().decode(unbase64url(proof.token.split(".")[1])!));
		expect(claims.nonce).toBe(await appleNonce(linux.key, proof.random));
		expect(claims.sub).toBe("frank");
		expect((await mine.go("POST", "/link/confirm", { state })).status).toBe(410);
	});

	it("works only in the browser that typed the code, so a sign-in link someone sends you can't add their machine", async () => {
		const victim = await Device.make("Victim's Mac");
		await victim.signIn("victim");
		const theirs = await Device.make("their box", "linux");
		const opened = await theirs.call("POST", "/v1/link", theirs.about());
		const attacker = new Browser("203.0.113.9");
		const page = await (await attacker.go("POST", "/link", { code: opened.body.code })).text();
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];

		const you = new Browser("198.51.100.20");
		const signedIn = await you.go("POST", "/link/test", { state, name: "victim" });
		expect(signedIn.status).toBe(403);
		expect((await you.go("GET", `/link/confirm?state=${state}`)).status).toBe(403);
		expect((await attacker.go("GET", `/link/confirm?state=${state}`)).status).toBe(200);
		expect(await (await attacker.go("GET", `/link/confirm?state=${state}`)).text()).not.toContain(
			"test:victim",
		);
		expect((await you.go("POST", "/link/confirm", { state })).status).toBe(403);
		expect((await theirs.call("POST", "/v1/link/poll")).body.status).toBe("pending");
		const account = await victim.call("GET", "/v1/account");
		expect(account.body.devices).toHaveLength(1);
	});

	it("forgets a sign-in when the code is typed again, so another browser can't take it over", async () => {
		const victim = await Device.make("Victim's Mac");
		await victim.signIn("victim2");
		const theirs = await Device.make("their other box", "linux");
		const opened = await theirs.call("POST", "/v1/link", theirs.about());
		const you = new Browser("198.51.100.21");
		const page = await (await you.go("POST", "/link", { code: opened.body.code })).text();
		const state = page.match(/name="state" value="([0-9a-f]{64})"/)![1];
		expect((await you.go("POST", "/link/test", { state, name: "victim2" })).status).toBe(303);

		const attacker = new Browser("203.0.113.10");
		await attacker.go("POST", "/link", { code: opened.body.code });
		const asked = await attacker.go("GET", `/link/confirm?state=${state}`);
		expect(await asked.text()).not.toContain("test:victim2");
		expect(await (await attacker.go("POST", "/link/confirm", { state })).text()).not.toContain(
			"is on your Kanna Cloud account",
		);
		expect((await victim.call("GET", "/v1/account")).body.devices).toHaveLength(1);
		expect((await you.go("POST", "/link/confirm", { state })).status).toBe(403);
	});

	it("drops a sign-in or a confirm that finishes after the code moved to another browser", async () => {
		const box = await Device.make("raced box", "linux");
		const opened = await box.call("POST", "/v1/link", box.about());
		const at = now();
		const found = (await links.byCode(env.DB, opened.body.code, at))!;
		await links.bindBrowser(env.DB, found.state, "a".repeat(64));
		const mine = (await links.byState(env.DB, found.state, at))!;
		await links.bindBrowser(env.DB, found.state, "b".repeat(64));
		expect(
			await links.signedIn(env.DB, mine, { provider: "test", subject: "late", email: null }),
		).toBe(false);
		expect((await links.byState(env.DB, found.state, at))!.signed_in).toBeNull();

		const theirs = (await links.byState(env.DB, found.state, at))!;
		expect(
			await links.signedIn(env.DB, theirs, { provider: "test", subject: "them", email: null }),
		).toBe(true);
		const signed = (await links.byState(env.DB, found.state, at))!;
		await links.bindBrowser(env.DB, found.state, "c".repeat(64));
		expect(await links.claim(env.DB, signed)).toBe(false);
	});

	it("locks a network out after ten wrong codes, even for the right one", async () => {
		const linux = await Device.make("box", "linux");
		const opened = await linux.call("POST", "/v1/link", linux.about());
		const ip = "203.0.113.50";
		for (let i = 1; i < WRONG_LIMIT; i++) {
			const wrong = await browse("POST", "/link", { code: "BBBB-BBBB" }, ip);
			expect(wrong.status).toBe(400);
		}
		const last = await browse("POST", "/link", { code: "BBBB-BBBB" }, ip);
		expect(last.status).toBe(429);
		const right = await browse("POST", "/link", { code: opened.body.code }, ip);
		expect(right.status).toBe(429);
		const elsewhere = await browse("POST", "/link", { code: opened.body.code }, "203.0.113.51");
		expect(elsewhere.status).toBe(200);
	});

	it("counts an IPv6 network by its /64", () => {
		expect(remoteOf("2001:db8:1:2:aaaa:bbbb:cccc:dddd")).toBe("2001:db8:1:2::/64");
		expect(remoteOf("2001:db8::1")).toBe("2001:db8:0:0::/64");
		expect(remoteOf("198.51.100.7")).toBe("198.51.100.7");
	});

	it("reads a code however it's typed", () => {
		expect(normal("wdjb-mjht")).toBe("WDJBMJHT");
		expect(normal("WDJB MJHT")).toBe("WDJBMJHT");
		expect(normal("WDJB-MJHA")).toBeNull();
		expect(normal("WDJB")).toBeNull();
	});
});

describe("the relay's check", () => {
	async function admit(key: string, token = "relay-token-for-tests"): Promise<[number, string]> {
		const response = await send(
			new Request("http://localhost/v1/relay/admit", {
				method: "POST",
				headers: { Authorization: `Bearer ${token}`, "X-Iroh-Endpoint-Id": key },
			}),
		);
		return [response.status, await response.text()];
	}

	it("admits a device on an account, and nothing else", async () => {
		const mac = await Device.make("Studio");
		const stranger = await Device.make("Stranger");
		expect(await admit(mac.key)).toEqual([403, "false"]);
		await mac.signIn("grace");
		expect(await admit(mac.key)).toEqual([200, "true"]);
		expect(await admit(stranger.key)).toEqual([403, "false"]);
		expect(await admit(mac.key, "wrong")).toEqual([401, "false"]);
	});
});

describe("Sign in with Apple's token", () => {
	async function apple(claims: Record<string, unknown>) {
		const pair = (await crypto.subtle.generateKey(
			{
				name: "RSASSA-PKCS1-v1_5",
				modulusLength: 2048,
				publicExponent: new Uint8Array([1, 0, 1]),
				hash: "SHA-256",
			},
			true,
			["sign", "verify"],
		)) as CryptoKeyPair;
		const jwk = {
			...((await crypto.subtle.exportKey("jwk", pair.publicKey)) as JsonWebKey),
			kid: "k1",
		};
		const head = base64url(utf8(JSON.stringify({ alg: "RS256", kid: "k1" })));
		const body = base64url(utf8(JSON.stringify(claims)));
		const sig = await crypto.subtle.sign(
			"RSASSA-PKCS1-v1_5",
			pair.privateKey,
			utf8(`${head}.${body}`),
		);
		return { token: `${head}.${body}.${base64url(sig)}`, keys: async () => [jwk] };
	}

	it("is accepted only for Kanna's app, unexpired, and bound to the device's key", async () => {
		const at = now();
		const key = "ab".repeat(32);
		const nonce = await appleNonce(key, "0123456789abcdef");
		const good = await apple({
			iss: APPLE_ISSUER,
			aud: "dev.kanna.app",
			sub: "001.apple",
			exp: at + 600,
			nonce,
			email: "x@privaterelay.appleid.com",
		});
		expect(await verifyAppleToken(good.token, ["dev.kanna.app"], nonce, at, good.keys)).toEqual({
			provider: "apple",
			subject: "001.apple",
			email: "x@privaterelay.appleid.com",
		});
		await expect(
			verifyAppleToken(
				good.token,
				["dev.kanna.app"],
				await appleNonce("cd".repeat(32), "0123456789abcdef"),
				at,
				good.keys,
			),
		).rejects.toMatchObject({ code: "bad_token" });
		await expect(
			verifyAppleToken(good.token, ["other.app"], nonce, at, good.keys),
		).rejects.toMatchObject({ code: "bad_token" });
		await expect(
			verifyAppleToken(good.token, ["dev.kanna.app"], nonce, at + 601, good.keys),
		).rejects.toMatchObject({ code: "expired_token" });
		const tampered = good.token.replace(
			/\.[^.]+\./,
			`.${base64url(utf8(JSON.stringify({ iss: APPLE_ISSUER, aud: "dev.kanna.app", sub: "002.other", exp: at + 600, nonce })))}.`,
		);
		await expect(
			verifyAppleToken(tampered, ["dev.kanna.app"], nonce, at, good.keys),
		).rejects.toMatchObject({ code: "bad_token" });
		const wrongIssuer = await apple({
			iss: "https://evil.example",
			aud: "dev.kanna.app",
			sub: "1",
			exp: at + 600,
			nonce,
		});
		await expect(
			verifyAppleToken(wrongIssuer.token, ["dev.kanna.app"], nonce, at, wrongIssuer.keys),
		).rejects.toMatchObject({ code: "bad_token" });
	});
});
