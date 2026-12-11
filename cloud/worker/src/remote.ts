import { DurableObject } from "cloudflare:workers";

export const WRONG_LIMIT = 10;
export const WINDOW_SECONDS = 3600;
export const LOCK_SECONDS = 3600;

type Record = { wrong: number[]; lockedUntil: number };

export class Remote extends DurableObject {
	private async load(now: number): Promise<Record> {
		const record = (await this.ctx.storage.get<Record>("record")) ?? { wrong: [], lockedUntil: 0 };
		record.wrong = record.wrong.filter((at) => at > now - WINDOW_SECONDS);
		return record;
	}

	async lockedUntil(now: number): Promise<number> {
		const record = await this.load(now);
		return record.lockedUntil > now ? record.lockedUntil : 0;
	}

	async wrong(now: number): Promise<number> {
		const record = await this.load(now);
		if (record.lockedUntil > now) {
			return record.lockedUntil;
		}
		record.wrong.push(now);
		if (record.wrong.length >= WRONG_LIMIT) {
			record.lockedUntil = now + LOCK_SECONDS;
			record.wrong = [];
		}
		await this.ctx.storage.put("record", record);
		return record.lockedUntil > now ? record.lockedUntil : 0;
	}
}

export function remoteOf(address: string): string {
	if (!address.includes(":")) {
		return address;
	}
	const [head, tail] = address.split("::");
	const left = head ? head.split(":") : [];
	const right = tail !== undefined && tail !== "" ? tail.split(":") : [];
	const groups =
		tail === undefined
			? left
			: [...left, ...Array(8 - left.length - right.length).fill("0"), ...right];
	return `${groups
		.slice(0, 4)
		.map((g) => parseInt(g || "0", 16).toString(16))
		.join(":")}::/64`;
}
