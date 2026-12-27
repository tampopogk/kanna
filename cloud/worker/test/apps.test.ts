import { env } from "cloudflare:workers";
import { describe, expect, it } from "vite-plus/test";
import { APP_DAYS, claimText, MAX_APPS } from "../src/apps.ts";
import { hex } from "../src/bytes.ts";
import { verify } from "../src/sign.ts";
import { admit, App } from "./app.ts";
import vectors from "./app-vectors.json";
import { Device, now, secretFromSeed } from "./device.ts";

const ADMITTED = [200, "true"];
const REFUSED = [403, "false"];

async function report(device: Device, apps: unknown) {
	return device.call("POST", "/v1/where", { relay: null, addrs: [], apps });
}

function errors(reply: { body: any }): [string, string][] {
	return reply.body.apps_refused.map((r: { key: string; error: string }) => [r.key, r.error]);
}

describe("an app's key on Kanna's relay", () => {
	it("signs its claim as the shared test vector does, byte for byte", async () => {
		expect(claimText(vectors.key, vectors.device, vectors.time)).toBe(vectors.message);
		expect(await verify(vectors.key, vectors.signature, vectors.message)).toBe(true);
		const secret = await secretFromSeed(vectors.seed);
		const signed = await crypto.subtle.sign(
			{ name: "Ed25519" },
			secret,
			new TextEncoder().encode(vectors.message),
		);
		expect(hex(signed)).toBe(vectors.signature);
	});

	it("is admitted once it has signed for the device that reports it", async () => {
		const mac = await Device.make("Studio");
		const app = await App.make();
		await mac.signIn("apps-ada");
		expect(await admit(app.key)).toEqual(REFUSED);
		const reply = await report(mac, [await app.claim(mac.key, now())]);
		expect(reply.status).toBe(200);
		expect(reply.body.apps_refused).toEqual([]);
		expect(await admit(app.key)).toEqual(ADMITTED);
	});

	it("isn't admitted on a device's word alone", async () => {
		const mac = await Device.make("Studio");
		const other = await Device.make("Mini");
		const app = await App.make();
		const forger = await App.make();
		await mac.signIn("apps-bob");
		await other.signIn("apps-bob");
		const bare = await report(mac, [app.key]);
		expect([bare.status, bare.body.error]).toEqual([400, "bad_request"]);
		const unsigned = await report(mac, [{ key: app.key, time: now() }]);
		expect(unsigned.status).toBe(400);
		const forged = await report(mac, [{ ...(await forger.claim(mac.key, now())), key: app.key }]);
		expect(forged.status).toBe(200);
		expect(errors(forged)).toEqual([[app.key, "app_unproven"]]);
		const borrowed = await report(mac, [await app.claim(other.key, now())]);
		expect(errors(borrowed)).toEqual([[app.key, "app_unproven"]]);
		const redated = await report(mac, [{ ...(await app.claim(mac.key, now() - 60)), time: now() }]);
		expect(errors(redated)).toEqual([[app.key, "app_unproven"]]);
		const itself = await report(mac, [{ key: mac.key, time: now(), signature: "0".repeat(128) }]);
		expect(errors(itself)).toEqual([[mac.key, "app_is_device"]]);
		expect(await admit(app.key)).toEqual(REFUSED);
	});

	it("is admitted for 30 days from when it signed, not from when the device last reported it", async () => {
		const mac = await Device.make("Studio");
		const app = await App.make();
		const late = await App.make();
		await mac.signIn("apps-cy");
		const old = now() - APP_DAYS * 86400 - 60;
		const stale = await report(mac, [await app.claim(mac.key, old)]);
		expect(errors(stale)).toEqual([[app.key, "app_stale"]]);
		expect(await admit(app.key)).toEqual(REFUSED);
		const ahead = await report(mac, [await late.claim(mac.key, now() + 3600)]);
		expect(errors(ahead)).toEqual([[late.key, "app_clock"]]);
		expect(await admit(late.key)).toEqual(REFUSED);
		const signed = now() - 86400;
		const claim = await app.claim(mac.key, signed);
		for (let i = 0; i < 2; i++) {
			expect((await report(mac, [claim])).body.apps_refused).toEqual([]);
		}
		const row = await env.DB.prepare("SELECT seen FROM apps WHERE key = ?")
			.bind(app.key)
			.first<{ seen: number }>();
		expect(row?.seen).toBe(signed);
		await env.DB.prepare("UPDATE apps SET seen = ? WHERE key = ?").bind(old, app.key).run();
		expect(await admit(app.key)).toEqual(REFUSED);
	});

	it("can't be squatted: another account's device needs the key's signature, and its own doesn't count", async () => {
		const mine = await Device.make("Studio");
		const theirs = await Device.make("Squatter");
		const app = await App.make();
		await mine.signIn("apps-dee");
		await theirs.signIn("apps-mallory");
		const squat = await report(theirs, [{ key: app.key, time: now(), signature: "ab".repeat(64) }]);
		expect(errors(squat)).toEqual([[app.key, "app_unproven"]]);
		const replayed = await report(theirs, [await app.claim(mine.key, now())]);
		expect(errors(replayed)).toEqual([[app.key, "app_unproven"]]);
		expect((await report(mine, [await app.claim(mine.key, now())])).body.apps_refused).toEqual([]);
		expect(await admit(app.key)).toEqual(ADMITTED);
	});

	it("registered to another account's device is refused with an error, until that registration lapses or its device leaves", async () => {
		const first = await Device.make("Studio");
		const second = await Device.make("Mini");
		const app = await App.make();
		await first.signIn("apps-eve");
		await second.signIn("apps-fay");
		await report(first, [await app.claim(first.key, now() - 10)]);
		const refused = await report(second, [await app.claim(second.key, now())]);
		expect(refused.status).toBe(200);
		expect(errors(refused)).toEqual([[app.key, "app_elsewhere"]]);
		expect(refused.body.apps_refused[0].message).toContain("another Kanna Cloud account");
		const held = () =>
			env.DB.prepare("SELECT device FROM apps WHERE key = ?")
				.bind(app.key)
				.first<{ device: string }>();
		expect((await held())?.device).toBe(first.key);
		await env.DB.prepare("UPDATE apps SET seen = ? WHERE key = ?")
			.bind(now() - APP_DAYS * 86400 - 1, app.key)
			.run();
		expect((await report(second, [await app.claim(second.key, now())])).body.apps_refused).toEqual(
			[],
		);
		expect((await held())?.device).toBe(second.key);
		expect(await admit(app.key)).toEqual(ADMITTED);
		const again = await report(first, [await app.claim(first.key, now() + 5)]);
		expect(errors(again)).toEqual([[app.key, "app_elsewhere"]]);
		await second.call("DELETE", `/v1/devices/${second.key}`);
		expect(await admit(app.key)).toEqual(REFUSED);
		expect((await report(first, [await app.claim(first.key, now())])).body.apps_refused).toEqual(
			[],
		);
		expect((await held())?.device).toBe(first.key);
	});

	it("moves between one account's devices to the one it signed for last", async () => {
		const studio = await Device.make("Studio");
		const mini = await Device.make("Mini");
		const app = await App.make();
		await studio.signIn("apps-gus");
		await mini.signIn("apps-gus");
		await report(studio, [await app.claim(studio.key, now() - 100)]);
		expect((await report(mini, [await app.claim(mini.key, now() - 50)])).body.apps_refused).toEqual(
			[],
		);
		const older = await report(studio, [await app.claim(studio.key, now() - 100)]);
		expect(errors(older)).toEqual([[app.key, "app_moved"]]);
		const row = await env.DB.prepare("SELECT device FROM apps WHERE key = ?")
			.bind(app.key)
			.first<{ device: string }>();
		expect(row?.device).toBe(mini.key);
		expect(await admit(app.key)).toEqual(ADMITTED);
	});

	it(`is one of at most ${MAX_APPS} a device has, however many requests it makes`, async () => {
		const mac = await Device.make("Studio");
		await mac.signIn("apps-hal");
		const made = await Promise.all(Array.from({ length: MAX_APPS + 2 }, () => App.make()));
		const sign = (apps: App[], time = now()) =>
			Promise.all(apps.map((a) => a.claim(mac.key, time)));
		const many = await report(mac, await sign(made));
		expect([many.status, many.body.error]).toEqual([400, "bad_request"]);
		expect((await report(mac, await sign(made.slice(0, 5)))).body.apps_refused).toEqual([]);
		const over = await report(mac, await sign(made.slice(5)));
		expect(errors(over)).toEqual([
			[made[8].key, "too_many_apps"],
			[made[9].key, "too_many_apps"],
		]);
		const count = async () =>
			(
				await env.DB.prepare("SELECT COUNT(*) AS n FROM apps WHERE device = ?")
					.bind(mac.key)
					.first<{ n: number }>()
			)?.n;
		expect(await count()).toBe(MAX_APPS);
		expect(await admit(made[7].key)).toEqual(ADMITTED);
		expect(await admit(made[9].key)).toEqual(REFUSED);
		expect(
			(await report(mac, await sign(made.slice(0, MAX_APPS), now() + 1))).body.apps_refused,
		).toEqual([]);
		await env.DB.prepare("UPDATE apps SET seen = ? WHERE key = ?")
			.bind(now() - APP_DAYS * 86400 - 1, made[0].key)
			.run();
		expect((await report(mac, await sign([made[9]]))).body.apps_refused).toEqual([]);
		expect(await count()).toBe(MAX_APPS);
		expect(await admit(made[9].key)).toEqual(ADMITTED);
		expect(await admit(made[0].key)).toEqual(REFUSED);
	});
});
