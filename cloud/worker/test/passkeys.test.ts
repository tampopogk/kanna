import { describe, expect, it } from "vite-plus/test";
import { wayRemovedStatement, wayStatement } from "../src/webauthn.ts";
import { Authenticator } from "./authenticator.ts";
import { Browser, Device, ORIGIN } from "./device.ts";

async function makeAccount(device: Device, authenticator: Authenticator) {
	const options = await device.call("POST", "/v1/passkey/new", device.about());
	expect(options.status).toBe(200);
	expect(options.body.made).toBe(true);
	const made = await authenticator.create(options.body, ORIGIN);
	const added = await device.call("POST", "/v1/passkey/add", {
		r: options.body.r,
		name: "test",
		...made,
	});
	expect(added.status).toBe(200);
	return added.body as { account: string; credential: string; publicKey: string };
}

async function signIn(device: Device, authenticator: Authenticator, tamper = {}) {
	const options = await device.call("POST", "/v1/passkey/begin", device.about());
	expect(options.status).toBe(200);
	const assertion = await authenticator.get(options.body, ORIGIN, tamper);
	return device.call("POST", "/v1/passkey/finish", {
		...device.about(),
		r: options.body.r,
		...assertion,
	});
}

describe("passkeys", () => {
	it("a new account by passkey, then a second device signs in with it", async () => {
		const phone = await Device.make("iPhone", "phone");
		const linux = await Device.make("box", "linux");
		const passkey = await Authenticator.make();
		const made = await makeAccount(phone, passkey);
		expect(made.credential).toBe(passkey.id);

		const first = await signIn(phone, passkey);
		expect(first.status).toBe(200);
		expect(first.body.account).toBe(made.account);
		const second = await signIn(linux, passkey);
		expect(second.body.account).toBe(made.account);

		const account = await linux.call("GET", "/v1/account");
		expect(account.body.passkeys).toHaveLength(1);
		expect(account.body.passkeys[0].link).toBeNull();
		const box = account.body.devices.find((d: { key: string }) => d.key === linux.key);
		expect(box.approved_by).toBe(`passkey:${passkey.id}`);
		expect(box.proof.provider).toBe("passkey");
		expect(box.proof.credential).toBe(passkey.id);
	});

	it("refuses an assertion for another key, a wrong origin or RP, a reused challenge and no user check", async () => {
		const phone = await Device.make("iPhone", "phone");
		const other = await Device.make("Other");
		const passkey = await Authenticator.make();
		await makeAccount(phone, passkey);

		const options = await other.call("POST", "/v1/passkey/begin", other.about());
		const theirs = await phone.call("POST", "/v1/passkey/begin", phone.about());
		const forOther = await passkey.get(options.body, ORIGIN);
		const stolen = await phone.call("POST", "/v1/passkey/finish", {
			...phone.about(),
			r: theirs.body.r,
			...forOther,
		});
		expect(stolen.body.error).toBe("bad_challenge");

		expect((await signIn(phone, passkey, { origin: "https://evil.example" })).body.error).toBe(
			"bad_passkey",
		);
		expect((await signIn(phone, passkey, { rpId: "evil.example" })).body.error).toBe("bad_passkey");
		expect((await signIn(phone, passkey, { flags: 0x01 })).body.error).toBe("bad_passkey");

		const once = await phone.call("POST", "/v1/passkey/begin", phone.about());
		const assertion = await passkey.get(once.body, ORIGIN);
		const body = { ...phone.about(), r: once.body.r, ...assertion };
		expect((await phone.call("POST", "/v1/passkey/finish", body)).status).toBe(200);
		expect((await phone.call("POST", "/v1/passkey/finish", body)).body.error).toBe("expired");
	});

	it("refuses a passkey no account has", async () => {
		const mac = await Device.make("Mac");
		const stranger = await Authenticator.make();
		expect((await signIn(mac, stranger)).body.error).toBe("no_passkey");
	});

	it("a device on the account adds a passkey only with the new passkey's signature over its key, and removes one", async () => {
		const mac = await Device.make("Mac");
		const other = await Device.make("Other");
		const box = await Device.make("box", "linux");
		await mac.signIn("alice");
		const passkey = await Authenticator.make();

		const options = await mac.call("POST", "/v1/passkey/new", mac.about());
		expect(options.body.made).toBe(false);
		const made = await passkey.create(options.body, ORIGIN);
		const unlinked = await mac.call("POST", "/v1/passkey/add", { r: options.body.r, ...made });
		expect(unlinked.body.error).toBe("no_link");

		const again = await mac.call("POST", "/v1/passkey/new", mac.about());
		const remade = await passkey.create(again.body, ORIGIN);
		const elsewhere = await other.call("POST", "/v1/passkey/begin", other.about());
		const theirs = await mac.call("POST", "/v1/passkey/begin", mac.about());
		const wrong = await passkey.get(elsewhere.body, ORIGIN);
		const refused = await mac.call("POST", "/v1/passkey/add", {
			r: again.body.r,
			link: { ...wrong, r: theirs.body.r },
			way: "test:alice",
			signature: await mac.signText(wayStatement(passkey.id, passkey.publicKey, "test:alice")),
			...remade,
		});
		expect(refused.body.error).toBe("bad_challenge");

		const third = await mac.call("POST", "/v1/passkey/new", mac.about());
		const made3 = await passkey.create(third.body, ORIGIN);
		const linking = await mac.call("POST", "/v1/passkey/begin", mac.about());
		const link = await passkey.get(linking.body, ORIGIN);
		const unvouched = await mac.call("POST", "/v1/passkey/add", {
			r: third.body.r,
			link: { ...link, r: linking.body.r },
			way: "test:alice",
			signature: await mac.signText(wayStatement(passkey.id, "other", "test:alice")),
			...made3,
		});
		expect(unvouched.body.error).toBe("bad_statement");
		const fourth = await mac.call("POST", "/v1/passkey/new", mac.about());
		const made4 = await passkey.create(fourth.body, ORIGIN);
		const relinking = await mac.call("POST", "/v1/passkey/begin", mac.about());
		const relink = await passkey.get(relinking.body, ORIGIN);
		const signature = await mac.signText(wayStatement(passkey.id, passkey.publicKey, "test:alice"));
		const added = await mac.call("POST", "/v1/passkey/add", {
			r: fourth.body.r,
			link: { ...relink, r: relinking.body.r },
			way: "test:alice",
			signature,
			name: "Mac, 14 Dec",
			...made4,
		});
		expect(added.status).toBe(200);
		const account = fourth.body.account;
		expect(added.body.account).toBe(account);

		const joined = await signIn(box, passkey);
		expect(joined.body.account).toBe(account);

		const listed = await mac.call("GET", "/v1/account");
		expect(listed.body.passkeys[0]).toMatchObject({
			name: "Mac, 14 Dec",
			added_by: mac.key,
			statement: signature,
			way: "test:alice",
		});
		expect(listed.body.passkeys[0].link).toMatchObject({
			provider: "passkey",
			credential: passkey.id,
			r: relinking.body.r,
			phone: false,
			at: relinking.body.at,
		});

		const forged = await mac.signText(wayRemovedStatement("acct-other", passkey.id));
		const bad = await mac.call("POST", "/v1/passkey/remove", {
			credential: passkey.id,
			signature: forged,
		});
		expect(bad.body.error).toBe("bad_statement");
		const removal = await mac.signText(wayRemovedStatement(account, passkey.id));
		const removed = await mac.call("POST", "/v1/passkey/remove", {
			credential: passkey.id,
			signature: removal,
		});
		expect(removed.status).toBe(200);
		const late = await Device.make("late");
		expect((await signIn(late, passkey)).body.error).toBe("no_passkey");
	});
});

function step(html: string): {
	challenge: string;
	rpId: string;
	r: string;
	handle: string;
	state: string;
} {
	const attr = (name: string) => html.match(new RegExp(`data-${name}="([^"]*)"`))![1];
	return {
		challenge: attr("challenge"),
		rpId: attr("rp"),
		handle: attr("handle"),
		r: html.match(/name="r" value="([0-9a-f]{64})"/)![1],
		state: html.match(/name="state" value="([0-9a-f]{64})"/)![1],
	};
}

describe("the link page's passkeys", () => {
	it("a machine with no app makes an account with a passkey on the page, and another joins with it", async () => {
		const linux = await Device.make("r720-1", "linux");
		const opened = await linux.call("POST", "/v1/link", linux.about());
		const browser = new Browser();
		const shown = await (await browser.go("POST", "/link", { code: opened.body.code })).text();
		expect(shown).toContain("Sign in with a passkey");
		const state = shown.match(/name="state" value="([0-9a-f]{64})"/)![1];

		const signInPage = await browser.go("GET", `/link/passkey?state=${state}`);
		expect(signInPage.headers.get("Content-Security-Policy")).toMatch(
			/script-src 'sha256-[A-Za-z0-9+/=]+'/,
		);
		expect(signInPage.headers.get("Content-Security-Policy")).toContain(
			"form-action 'self' kanna-cloud:;",
		);
		expect(await signInPage.text()).toContain("I have no Kanna passkey");

		const newPage = await (await browser.go("GET", `/link/passkey/new?state=${state}`)).text();
		const create = step(newPage);
		const passkey = await Authenticator.make();
		const made = await passkey.create(create, ORIGIN);
		const saved = await browser.go("POST", "/link/passkey/made", { state, r: create.r, ...made });
		expect(saved.status).toBe(303);
		expect(saved.headers.get("Location")).toBe(`${ORIGIN}/link/passkey?state=${state}`);

		const get = step(await (await browser.go("GET", `/link/passkey?state=${state}`)).text());
		const assertion = await passkey.get(get, ORIGIN);
		const signedIn = await browser.go("POST", "/link/passkey", {
			state,
			r: get.r,
			...assertion,
			userHandle: assertion.userHandle ?? "",
		});
		expect(signedIn.headers.get("Location")).toBe(`${ORIGIN}/link/confirm?state=${state}`);
		const asked = await (await browser.go("GET", `/link/confirm?state=${state}`)).text();
		expect(asked).toContain("Signed in as <strong>your passkey</strong>");
		await browser.go("POST", "/link/confirm", { state });
		const polled = await linux.call("POST", "/v1/link/poll");
		expect(polled.body.status).toBe("joined");

		const account = await linux.call("GET", "/v1/account");
		expect(account.body.devices[0].proof).toMatchObject({
			provider: "passkey",
			credential: passkey.id,
		});

		const mac = await Device.make("Mac");
		const app = await mac.call("POST", "/v1/link", { ...mac.about(), app: true });
		const ticket = new URL(app.body.start).searchParams.get("ticket");
		const appBrowser = new Browser();
		const straight = await appBrowser.go("GET", `/link/app?ticket=${ticket}&with=passkey`);
		expect(straight.status).toBe(302);
		const appStep = step(
			await (
				await appBrowser.go(
					"GET",
					new URL(straight.headers.get("Location")!).pathname +
						new URL(straight.headers.get("Location")!).search,
				)
			).text(),
		);
		const appAssertion = await passkey.get(appStep, ORIGIN);
		const back = await appBrowser.go("POST", "/link/passkey", {
			state: appStep.state,
			r: appStep.r,
			...appAssertion,
			userHandle: appAssertion.userHandle ?? "",
		});
		const proof = new URL(back.headers.get("Location")!).searchParams.get("proof");
		const finished = await mac.call("POST", "/v1/link/finish", { proof });
		expect(finished.body).toMatchObject({ status: "joined", account: account.body.account });
	});

	it("refuses a page sign-in whose passkey signed another device's challenge", async () => {
		const owner = await Device.make("Owner");
		const passkey = await Authenticator.make();
		await makeAccount(owner, passkey);
		const linux = await Device.make("box", "linux");
		const opened = await linux.call("POST", "/v1/link", linux.about());
		const browser = new Browser();
		const shown = await (await browser.go("POST", "/link", { code: opened.body.code })).text();
		const state = shown.match(/name="state" value="([0-9a-f]{64})"/)![1];
		const get = step(await (await browser.go("GET", `/link/passkey?state=${state}`)).text());
		const other = await owner.call("POST", "/v1/passkey/begin", owner.about());
		const assertion = await passkey.get(other.body, ORIGIN);
		const refused = await browser.go("POST", "/link/passkey", {
			state,
			r: get.r,
			...assertion,
			userHandle: "",
		});
		expect(refused.status).toBe(400);
	});
});

describe("the shared passkey vector", () => {
	it("checks a real browser's assertion over a challenge holding the device key", async () => {
		const { challengeFor, verifyAssertion } = await import("../src/webauthn.ts");
		const vectors = (await import("./passkey-vectors.json")).default;
		const relying = { rpId: vectors.rpId, origin: vectors.origin };
		const { r, phone, at } = vectors.proof;
		const challenge = await challengeFor(vectors.key, r, phone, at);
		await expect(
			verifyAssertion(vectors.proof, vectors.public_key, challenge, relying),
		).resolves.toBeTruthy();
		const other = await challengeFor("00".repeat(32), r, phone, at);
		await expect(
			verifyAssertion(vectors.proof, vectors.public_key, other, relying),
		).rejects.toThrow();
	});
});

describe("adding a passkey from an app", () => {
	it("makes it, has it sign the device's key, and hands both to the app on its own scheme", async () => {
		const mac = await Device.make("Mac");
		await mac.signIn("carol");
		const begun = await mac.call("POST", "/v1/passkey/new", { ...mac.about(), app: true });
		expect(begun.body.callback).toBe("kanna-cloud");
		const browser = new Browser();
		const start = new URL(begun.body.start);
		const page = await (await browser.go("GET", start.pathname + start.search)).text();
		expect(page).toContain("Add a passkey");
		const passkey = await Authenticator.make();
		const created = step(
			page.replace("<form", '<input name="state" value="' + "0".repeat(64) + '"><form'),
		);
		expect(created.challenge).toBe(begun.body.challenge);
		const made = await passkey.create(created, ORIGIN);
		const confirm = await (
			await browser.go("POST", "/link/passkey/add", { r: begun.body.r, ...made })
		).text();
		expect(confirm).toContain("Confirm the new passkey");
		expect(confirm).toContain(`data-allow="${passkey.id}"`);
		const linking = {
			challenge: confirm.match(/data-challenge="([^"]*)"/)![1],
			rpId: confirm.match(/data-rp="([^"]*)"/)![1],
		};
		const carried = Object.fromEntries(
			[...confirm.matchAll(/name="(made_[A-Za-z]+|r)" value="([^"]*)"/g)].map((m) => [m[1], m[2]]),
		);
		const link = await passkey.get(linking, ORIGIN);
		const back = await browser.go("POST", "/link/passkey/added", {
			...carried,
			...link,
			userHandle: "",
		});
		const location = new URL(back.headers.get("Location")!);
		expect(location.protocol).toBe("kanna-cloud:");
		const returned = Object.fromEntries(location.searchParams);
		expect(Number(returned.at)).toBe(begun.body.at);
		const added = await mac.call("POST", "/v1/passkey/add", {
			r: returned.r,
			way: "test:carol",
			signature: await mac.signText(wayStatement(passkey.id, passkey.publicKey, "test:carol")),
			clientDataJSON: returned.clientDataJSON,
			attestationObject: returned.attestationObject,
			link: {
				r: returned.link_r,
				credential: returned.link_credential,
				clientDataJSON: returned.link_clientDataJSON,
				authenticatorData: returned.link_authenticatorData,
				signature: returned.link_signature,
			},
			name: "Mac",
		});
		expect(added.status).toBe(200);
		const box = await Device.make("box", "linux");
		expect((await signIn(box, passkey)).body.account).toBe(begun.body.account);
	});
});

describe("adding a passkey from an app with Kanna's own address", () => {
	it("comes back on /link/back, which only Kanna's apps can catch", async () => {
		const mac = await Device.make("Mac");
		await mac.signIn("erin");
		const begun = await mac.call("POST", "/v1/passkey/new", {
			...mac.about(),
			app: true,
			callback: "https",
		});
		expect(begun.body.callback).toBe(`${ORIGIN}/link/back`);
		const start = new URL(begun.body.start);
		const page = await (await new Browser().go("GET", start.pathname + start.search)).text();
		expect(page).toContain('name="back" value="https"');
		const passkey = await Authenticator.make();
		const made = await passkey.create(
			{
				challenge: page.match(/data-challenge="([^"]*)"/)![1],
				rpId: page.match(/data-rp="([^"]*)"/)![1],
				handle: page.match(/data-handle="([^"]*)"/)![1],
			},
			ORIGIN,
		);
		const confirm = await (
			await new Browser().go("POST", "/link/passkey/add", {
				r: begun.body.r,
				back: "https",
				...made,
			})
		).text();
		expect(confirm).toContain('name="back" value="https"');
		const back = await new Browser().go("POST", "/link/passkey/added", { back: "https", r: "x" });
		expect(back.headers.get("Location")).toMatch(/^http:\/\/localhost\/link\/back\?r=/);
	});
});
