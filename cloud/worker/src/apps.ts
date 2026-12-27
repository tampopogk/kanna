import { Refused } from "./identity.ts";
import { SKEW_SECONDS, verify } from "./sign.ts";

export const APP_DOMAIN = "kanna/cloud/1/app";
export const APP_DAYS = 30;
export const MAX_APPS = 8;

export type Claim = { key: string; time: number; signature: string };
export type RefusedApp = { key: string; error: string; message: string };

export function claimText(app: string, device: string, time: number): string {
	return [APP_DOMAIN, app, device, String(time)].join("\n");
}

export function claims(value: unknown): Claim[] {
	if (value === undefined || value === null) {
		return [];
	}
	const bad = () =>
		new Refused(
			400,
			"bad_request",
			`apps is a list of at most ${MAX_APPS} of {key, time, signature}, each signed by the app's key`,
		);
	if (!Array.isArray(value) || value.length > MAX_APPS) {
		throw bad();
	}
	return value.map((given: { key?: unknown; time?: unknown; signature?: unknown } | null) => {
		if (
			typeof given?.key !== "string" ||
			!/^[0-9a-f]{64}$/.test(given.key) ||
			typeof given.time !== "number" ||
			!Number.isSafeInteger(given.time) ||
			given.time < 0 ||
			typeof given.signature !== "string" ||
			!/^[0-9a-f]{128}$/.test(given.signature)
		) {
			throw bad();
		}
		return { key: given.key, time: given.time, signature: given.signature };
	});
}

const STORE = `INSERT INTO apps (key, device, seen)
SELECT ?1, ?2, ?3
WHERE (SELECT COUNT(*) FROM apps WHERE device = ?2 AND key <> ?1) < ?4
ON CONFLICT(key) DO UPDATE SET device = excluded.device, seen = excluded.seen
WHERE excluded.seen > apps.seen AND (
	apps.device = excluded.device
	OR apps.seen <= ?5
	OR (SELECT account FROM devices WHERE key = apps.device) = (SELECT account FROM devices WHERE key = excluded.device)
)`;

export async function register(
	db: D1Database,
	device: string,
	account: string,
	given: Claim[],
	now: number,
): Promise<RefusedApp[]> {
	const cutoff = now - APP_DAYS * 86400;
	const refused: RefusedApp[] = [];
	const proven = new Map<string, Claim>();
	for (const claim of given) {
		const refuse = (error: string, message: string) =>
			refused.push({ key: claim.key, error, message });
		if (claim.key === device) {
			refuse("app_is_device", "an app's key is its own, not its device's");
		} else if (claim.time > now + SKEW_SECONDS) {
			refuse("app_clock", "the app key's signature is dated in the future: check the clock");
		} else if (claim.time <= cutoff) {
			refuse(
				"app_stale",
				`the app key's signature is more than ${APP_DAYS} days old: the app signs a new one`,
			);
		} else if (
			!(await verify(claim.key, claim.signature, claimText(claim.key, device, claim.time)))
		) {
			refuse("app_unproven", "the app's key hasn't signed for this device");
		} else if ((proven.get(claim.key)?.time ?? -1) < claim.time) {
			proven.set(claim.key, claim);
		}
	}
	if (proven.size === 0) {
		return refused;
	}
	const keys = [...proven.keys()];
	const results = await db.batch<{ key: string; device: string; account: string }>([
		db.prepare("DELETE FROM apps WHERE device = ? AND seen <= ?").bind(device, cutoff),
		...keys.map((key) =>
			db.prepare(STORE).bind(key, device, proven.get(key)!.time, MAX_APPS, cutoff),
		),
		db
			.prepare(
				`SELECT a.key, a.device, d.account FROM apps a JOIN devices d ON d.key = a.device WHERE a.key IN (${keys.map(() => "?").join(", ")})`,
			)
			.bind(...keys),
	]);
	const held = new Map(results[results.length - 1].results.map((row) => [row.key, row]));
	for (const key of keys) {
		const row = held.get(key);
		if (!row) {
			refused.push({
				key,
				error: "too_many_apps",
				message: `this device already has ${MAX_APPS} apps on Kanna's relay`,
			});
		} else if (row.device !== device && row.account === account) {
			refused.push({
				key,
				error: "app_moved",
				message: "the app's key signed for another of your devices more recently",
			});
		} else if (row.device !== device) {
			refused.push({
				key,
				error: "app_elsewhere",
				message:
					"the app's key is registered to a device on another Kanna Cloud account: remove that device there, or wait until its registration lapses",
			});
		}
	}
	return refused;
}
