import { describe, expect, it } from "vite-plus/test";
import { wayRemovedStatement, wayStatement } from "../src/webauthn.ts";
import { Authenticator } from "./authenticator.ts";
import { Device, ORIGIN } from "./device.ts";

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
		expect(account.body.passkeys[0].statement).toBeNull();
		const box = account.body.devices.find((d: { key: string }) => d.key === linux.key);
		expect(box.approved_by).toBe(`passkey:${passkey.id}`);
		expect(box.proof.type).toBe("passkey");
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

	it("a device on the account adds a passkey only with its signature over it, and removes one", async () => {
		const mac = await Device.make("Mac");
		const box = await Device.make("box", "linux");
		await mac.signIn("alice");
		const passkey = await Authenticator.make();

		const options = await mac.call("POST", "/v1/passkey/new", mac.about());
		expect(options.body.made).toBe(false);
		const made = await passkey.create(options.body, ORIGIN);
		const unsigned = await mac.call("POST", "/v1/passkey/add", { r: options.body.r, ...made });
		expect(unsigned.body.error).toBe("bad_statement");

		const again = await mac.call("POST", "/v1/passkey/new", mac.about());
		const remade = await passkey.create(again.body, ORIGIN);
		const account = again.body.account;
		const signature = await mac.signText(
			wayStatement(account, passkey.id, (await peek(remade)).publicKey),
		);
		const added = await mac.call("POST", "/v1/passkey/add", {
			r: again.body.r,
			signature,
			name: "Mac, 14 Dec",
			...remade,
		});
		expect(added.status).toBe(200);
		expect(added.body.account).toBe(account);

		const joined = await signIn(box, passkey);
		expect(joined.body.account).toBe(account);

		const listed = await mac.call("GET", "/v1/account");
		expect(listed.body.passkeys[0]).toMatchObject({
			name: "Mac, 14 Dec",
			added_by: mac.key,
			statement: signature,
		});

		const bad = await mac.call("POST", "/v1/passkey/remove", { credential: passkey.id, signature });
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

	it("a test sign-in carries no proof", async () => {
		const mac = await Device.make("Mac");
		await mac.signIn("bob");
		const account = await mac.call("GET", "/v1/account");
		expect(account.body.devices[0].proof).toBeNull();
	});
});

async function peek(made: { attestationObject: string }): Promise<{ publicKey: string }> {
	const { decodeCbor } = await import("../src/webauthn.ts");
	const { base64url, unbase64url } = await import("../src/bytes.ts");
	const object = decodeCbor(unbase64url(made.attestationObject)!).value as Map<string, Uint8Array>;
	const data = object.get("authData")!;
	const length = (data[53] << 8) | data[54];
	return { publicKey: base64url(data.slice(55 + length)) };
}
