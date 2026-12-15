import { readFileSync, writeFileSync } from "node:fs";
import { hex, random } from "../src/bytes.ts";
import { sign } from "../src/sign.ts";
import { Authenticator } from "./authenticator.ts";

const [command, file, url, name] = process.argv.slice(2);

function attr(page: string, key: string): string {
	return page.match(new RegExp(`data-${key}="([^"]*)"`))?.[1] ?? "";
}

async function make(): Promise<unknown> {
	const start = new URL(url);
	const page = await (await fetch(start)).text();
	const r = page.match(/name="r" value="([0-9a-f]{64})"/)?.[1];
	if (!r) {
		throw new Error(`no passkey page: ${page.slice(0, 300)}`);
	}
	const passkey = await Authenticator.make();
	const made = await passkey.create(
		{ challenge: attr(page, "challenge"), rpId: attr(page, "rp"), handle: attr(page, "handle") },
		start.origin,
	);
	const confirm = await (
		await fetch(new URL("/link/passkey/add", start.origin), {
			method: "POST",
			body: new URLSearchParams({ r, ...made }),
		})
	).text();
	const carried = Object.fromEntries(
		[...confirm.matchAll(/name="(made_[A-Za-z]+|r|back)" value="([^"]*)"/g)].map((m) => [
			m[1],
			m[2],
		]),
	);
	const link = await passkey.get(
		{ challenge: attr(confirm, "challenge"), rpId: attr(confirm, "rp") },
		start.origin,
	);
	const back = await fetch(new URL("/link/passkey/added", start.origin), {
		method: "POST",
		redirect: "manual",
		body: new URLSearchParams({ ...carried, ...link, userHandle: "" }),
	});
	writeFileSync(file, await passkey.save());
	return Object.fromEntries(new URL(back.headers.get("Location") ?? "").searchParams);
}

async function signIn(): Promise<unknown> {
	const passkey = await Authenticator.load(readFileSync(file, "utf8"));
	const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
		"sign",
		"verify",
	])) as CryptoKeyPair;
	const key = hex((await crypto.subtle.exportKey("raw", pair.publicKey)) as ArrayBuffer);
	const call = async (path: string, body: unknown) => {
		const text = JSON.stringify(body);
		const time = Math.floor(Date.now() / 1000);
		const nonce = random(16);
		const response = await fetch(new URL(path, url), {
			method: "POST",
			body: text,
			headers: {
				"Kanna-Key": key,
				"Kanna-Time": String(time),
				"Kanna-Nonce": nonce,
				"Kanna-Signature": await sign(pair.privateKey, "POST", path, time, nonce, text),
				"Content-Type": "application/json",
			},
		});
		return response.json() as Promise<Record<string, unknown>>;
	};
	const about = { key, name, kind: "linux" };
	const begun = await call("/v1/passkey/begin", about);
	const assertion = await passkey.get(
		begun as { challenge: string; rpId: string },
		new URL(url).origin,
	);
	return { key, ...(await call("/v1/passkey/finish", { ...about, r: begun.r, ...assertion })) };
}

async function authenticator(): Promise<unknown> {
	const asked = JSON.parse(readFileSync("/dev/stdin", "utf8")) as {
		rpId: string;
		challenge: string;
		handle?: string;
	};
	const origin = new URL(url).origin;
	if (name === "make") {
		const passkey = await Authenticator.make();
		const made = await passkey.create(
			{ challenge: asked.challenge, rpId: asked.rpId, handle: asked.handle ?? "" },
			origin,
		);
		writeFileSync(file, await passkey.save());
		return { credential: passkey.id, ...made };
	}
	let saved: string;
	try {
		saved = readFileSync(file, "utf8");
	} catch {
		return { cancelled: true };
	}
	return (await Authenticator.load(saved)).get(asked, origin);
}

const result =
	command === "make"
		? await make()
		: command === "signin"
			? await signIn()
			: command === "authenticator"
				? await authenticator()
				: null;
if (result === null) {
	console.error(
		"usage: stand-in.ts make FILE START_URL | signin FILE WORKER NAME | authenticator FILE WORKER sign|make <request.json",
	);
	process.exit(2);
}
console.log(JSON.stringify(result));
