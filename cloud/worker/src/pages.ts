import type { Link } from "./links.ts";

export function escape(text: string): string {
	return text.replace(
		/[&<>"']/g,
		(c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!,
	);
}

const STYLE = `
:root { color-scheme: light dark; --fg: #1d1d1f; --muted: #6e6e73; --line: #d2d2d7; --bg: #fff; --card: #f5f5f7; --accent: #0a6cff; --bad: #c62828; }
@media (prefers-color-scheme: dark) { :root { --fg: #f5f5f7; --muted: #a1a1a6; --line: #3a3a3c; --bg: #000; --card: #1c1c1e; --accent: #409cff; --bad: #ff6b6b; } }
* { box-sizing: border-box; }
body { margin: 0; font: 17px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; color: var(--fg); background: var(--bg); }
main { max-width: 28rem; margin: 12vh auto 2rem; padding: 0 1.25rem; }
h1 { font-size: 1.6rem; margin: 0 0 .5rem; }
p { margin: .5rem 0 1rem; }
.muted { color: var(--muted); }
.bad { color: var(--bad); }
.card { background: var(--card); border-radius: 14px; padding: 1rem 1.1rem; margin: 1rem 0; }
.card dt { color: var(--muted); font-size: .85rem; }
.card dd { margin: 0 0 .6rem; }
input[type=text] { width: 100%; font: 600 1.6rem ui-monospace, Menlo, monospace; letter-spacing: .12em; text-transform: uppercase; text-align: center; padding: .6rem; border: 1px solid var(--line); border-radius: 12px; background: var(--bg); color: var(--fg); }
input.name { font: inherit; letter-spacing: 0; text-transform: none; text-align: left; }
button, a.button { display: block; width: 100%; margin: .6rem 0; padding: .75rem; font-family: inherit; font-size: 1rem; font-weight: 600; text-align: center; text-decoration: none; border-radius: 12px; border: 1px solid var(--line); background: var(--bg); color: var(--fg); cursor: pointer; }
button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
form { margin: 0; }
`;

export const PASSKEY_SCRIPT = `const b64u = (b) => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\\+/g, "-").replace(/\\//g, "_").replace(/=+$/, "");
const unb = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
const button = document.getElementById("passkey");
const form = document.getElementById("result");
const problem = document.getElementById("problem");
button.addEventListener("click", async () => {
	const d = button.dataset;
	try {
		if (d.mode === "get") {
			const allow = d.allow ? [{ type: "public-key", id: unb(d.allow) }] : [];
			const c = await navigator.credentials.get({ publicKey: { challenge: unb(d.challenge), rpId: d.rp, allowCredentials: allow, userVerification: "required", timeout: 120000 } });
			form.credential.value = b64u(c.rawId);
			form.clientDataJSON.value = b64u(c.response.clientDataJSON);
			form.authenticatorData.value = b64u(c.response.authenticatorData);
			form.signature.value = b64u(c.response.signature);
			form.userHandle.value = c.response.userHandle ? b64u(c.response.userHandle) : "";
		} else {
			const c = await navigator.credentials.create({ publicKey: { challenge: unb(d.challenge), rp: { id: d.rp, name: "Kanna Cloud" }, user: { id: unb(d.handle), name: "Kanna Cloud", displayName: "Kanna Cloud" }, pubKeyCredParams: [{ type: "public-key", alg: -7 }, { type: "public-key", alg: -8 }], authenticatorSelection: { residentKey: "required", userVerification: "required" }, attestation: "none", timeout: 120000 } });
			form.clientDataJSON.value = b64u(c.response.clientDataJSON);
			form.attestationObject.value = b64u(c.response.attestationObject);
		}
		form.submit();
	} catch {
		problem.textContent = "The passkey sheet closed without a passkey. Try again, or sign in another way.";
	}
});`;

let scriptHash: string | null = null;

async function passkeyScriptHash(): Promise<string> {
	if (!scriptHash) {
		const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(PASSKEY_SCRIPT));
		scriptHash = btoa(String.fromCharCode(...new Uint8Array(digest)));
	}
	return scriptHash;
}

export type PasskeyStep = {
	mode: "get" | "create";
	action?: string;
	state: string;
	rp: string;
	challenge: string;
	r: string;
	handle?: string;
	back?: "https";
	allow?: string;
	carry?: Record<string, string>;
};

export async function passkey(step: PasskeyStep, deviceName: string): Promise<Response> {
	const fields = [
		"credential",
		"clientDataJSON",
		"authenticatorData",
		"signature",
		"userHandle",
		"attestationObject",
	]
		.map((f) => `<input type="hidden" name="${f}">`)
		.join("");
	const action = step.action ?? (step.mode === "get" ? "/link/passkey" : "/link/passkey/made");
	const adding = step.action === "/link/passkey/add";
	const linking = step.action === "/link/passkey/added";
	const title = linking
		? "Confirm the new passkey"
		: step.mode === "get"
			? "Sign in with a passkey"
			: adding
				? "Add a passkey"
				: "Make a Kanna passkey";
	const lead = linking
		? "One more touch: the new passkey signs this machine's key, so your other devices can see it belongs with them."
		: adding
			? "This makes another passkey for your Kanna Cloud account, saved by your browser or password manager. Then it signs this machine's key, so your other devices accept it."
			: step.mode === "get"
				? `Your passkey signs in <strong>${escape(deviceName)}</strong>. Your browser shows the passkeys it has for Kanna Cloud, or a QR code for one on another device.`
				: `This makes a passkey for a new Kanna Cloud account, saved by your browser or password manager. Then you sign in with it to add <strong>${escape(deviceName)}</strong>.`;
	const response = page(
		title,
		`<h1>${title}</h1>
<p>${lead}</p>
<p class="bad" id="problem"></p>
<button class="primary" id="passkey" type="button" data-mode="${step.mode}" data-rp="${escape(step.rp)}" data-challenge="${escape(step.challenge)}" data-handle="${escape(step.handle ?? "")}" data-allow="${escape(step.allow ?? "")}">${linking ? "Confirm with the passkey" : step.mode === "get" ? "Use my passkey" : "Make a passkey"}</button>
<form id="result" method="post" action="${action}">${step.state ? `<input type="hidden" name="state" value="${escape(step.state)}">` : ""}${step.back ? `<input type="hidden" name="back" value="${step.back}">` : ""}${Object.entries(
			step.carry ?? {},
		)
			.map(([k, v]) => `<input type="hidden" name="${escape(k)}" value="${escape(v)}">`)
			.join("")}<input type="hidden" name="r" value="${escape(step.r)}">${fields}</form>
${step.mode === "get" && step.state ? `<a class="button" href="/link/passkey/new?state=${escape(step.state)}">I have no Kanna passkey: make one</a>` : ""}
<script>${PASSKEY_SCRIPT}</script>`,
	);
	response.headers.set(
		"Content-Security-Policy",
		`default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-${await passkeyScriptHash()}'; form-action 'self' kanna-cloud:; frame-ancestors 'none'`,
	);
	return response;
}

export function page(title: string, body: string, status = 200): Response {
	const html = `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="referrer" content="no-referrer"><title>${escape(title)} · Kanna Cloud</title><style>${STYLE}</style></head><body><main>${body}</main></body></html>`;
	return new Response(html, {
		status,
		headers: {
			"Content-Type": "text/html; charset=utf-8",
			"Content-Security-Policy":
				"default-src 'none'; style-src 'unsafe-inline'; form-action 'self' https://appleid.apple.com; frame-ancestors 'none'",
			"Cache-Control": "no-store",
		},
	});
}

function ago(seconds: number): string {
	if (seconds < 60) {
		return "just now";
	}
	const minutes = Math.round(seconds / 60);
	return `${minutes} minute${minutes === 1 ? "" : "s"} ago`;
}

const KIND_NAMES = { mac: "Mac", linux: "Linux machine", phone: "phone" } as const;

export function deviceCard(link: Link, now: number): string {
	return `<dl class="card"><dt>Device</dt><dd><strong>${escape(link.name)}</strong></dd><dt>Kind</dt><dd>${KIND_NAMES[link.kind]}</dd><dt>Asked from</dt><dd>${escape(link.place ?? "unknown")}</dd><dt>Asked</dt><dd>${ago(now - link.made)}</dd></dl>`;
}

export function enterCode(code: string, problem: string | null): Response {
	return page(
		"Add a device",
		`<h1>Add a device to Kanna Cloud</h1>
<p class="muted">${code && !problem ? "Check this is the code your device shows, then continue." : "Type the code the device shows: Kanna's Machines page, or <code>kanna cloud join</code>, shows it."}</p>
${problem ? `<p class="bad">${escape(problem)}</p>` : ""}
<form method="post" action="/link"><input type="text" name="code" value="${escape(code)}" placeholder="XXXX-XXXX" autocomplete="off" autocapitalize="characters" spellcheck="false" autofocus><button class="primary" type="submit">Continue</button></form>`,
		problem ? 400 : 200,
	);
}

export type Providers = { apple: boolean; test: boolean };

function signInButtons(link: Link, providers: Providers): string {
	const state = escape(link.state);
	return [
		providers.apple
			? `<a class="button" href="/link/apple?state=${state}">Sign in with Apple</a>`
			: "",
		`<a class="button" href="/link/passkey?state=${state}">Sign in with a passkey</a>`,
		providers.test
			? `<form method="post" action="/link/test"><input type="hidden" name="state" value="${state}"><input class="name" type="text" name="name" placeholder="test account name" required><button type="submit">Sign in as a test account</button></form>`
			: "",
	].join("");
}

export function chooseSignIn(link: Link, now: number, providers: Providers): Response {
	const buttons = signInButtons(link, providers);
	return page(
		"Is this your device?",
		`<h1>Is this your device?</h1>
<p>Sign in only if you started <code>kanna cloud join</code> on it just now. Someone who sent you a code is asking to add their machine to your account.</p>
${deviceCard(link, now)}
${buttons || `<p class="bad">This Kanna Cloud has no way to sign in set up.</p>`}`,
	);
}

export function signInFromApp(link: Link, providers: Providers): Response {
	const buttons = signInButtons(link, providers);
	return page(
		"Sign in to Kanna Cloud",
		`<h1>Sign in to Kanna Cloud</h1>
<p>Sign in to put <strong>${escape(link.name)}</strong> on your account.</p>
${buttons || `<p class="bad">This Kanna Cloud has no way to sign in set up.</p>`}`,
	);
}

export function confirm(link: Link, who: string, now: number): Response {
	const state = escape(link.state);
	return page(
		"Add this device?",
		`<h1>Add this device?</h1>
<p>Signed in as <strong>${escape(who)}</strong>. Once added, it is one of your machines: your other devices can reach it, and it can reach them.</p>
${deviceCard(link, now)}
<form method="post" action="/link/confirm"><input type="hidden" name="state" value="${state}"><button class="primary" type="submit">Add ${escape(link.name)}</button></form>
<a class="button" href="/link">Cancel</a>`,
	);
}

export function done(link: Link): Response {
	return page(
		"Added",
		`<h1>Added</h1><p><strong>${escape(link.name)}</strong> is on your Kanna Cloud account. You can close this page.</p>`,
	);
}

export function problem(title: string, message: string, status: number): Response {
	return page(
		title,
		`<h1>${escape(title)}</h1><p>${escape(message)}</p><a class="button" href="/link">Start again</a>`,
		status,
	);
}

export function appleContinue(state: string, token: string): Response {
	return page(
		"Signed in with Apple",
		`<h1>Signed in with Apple</h1>
<p>One more step, in this browser.</p>
<form method="post" action="/link/apple/done"><input type="hidden" name="state" value="${escape(state)}"><input type="hidden" name="id_token" value="${escape(token)}"><button class="primary" type="submit">Continue</button></form>`,
	);
}
