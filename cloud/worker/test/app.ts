import { hex, utf8 } from "../src/bytes.ts";
import { type Claim, claimText } from "../src/apps.ts";
import { send } from "./device.ts";

export class App {
	private constructor(
		readonly key: string,
		private readonly secret: CryptoKey,
	) {}

	static async make(): Promise<App> {
		const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
			"sign",
			"verify",
		])) as CryptoKeyPair;
		const raw = (await crypto.subtle.exportKey("raw", pair.publicKey)) as ArrayBuffer;
		return new App(hex(raw), pair.privateKey);
	}

	async claim(device: string, time: number): Promise<Claim> {
		const text = claimText(this.key, device, time);
		const signature = hex(await crypto.subtle.sign({ name: "Ed25519" }, this.secret, utf8(text)));
		return { key: this.key, time, signature };
	}
}

export async function admit(
	key: string,
	token = "relay-token-for-tests",
): Promise<[number, string]> {
	const response = await send(
		new Request("http://localhost/v1/relay/admit", {
			method: "POST",
			headers: { Authorization: `Bearer ${token}`, "X-Iroh-Endpoint-Id": key },
		}),
	);
	return [response.status, await response.text()];
}
