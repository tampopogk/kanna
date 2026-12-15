# Kanna Cloud: The Service

**Status:** **approved** (11 Dec 2026), being built on branch `cloud-sign-in`: the service moves to Cloudflare Workers. Built today: [Cloud V1](cloud-service-v1.md), `kanna-cloud serve` on r720-1, reached over iroh on the home LAN, which this replaces · **Part of:** [Kanna Cloud](kanna-cloud.md) · **Beside:** [relays](cloud-relays.md) · **Order:** [build order](machines-build-order.md#kanna-cloud) · **Trust and pairing:** [signing in pairs your devices](cloud-pairing.md)

Kanna Cloud's service is its control plane: accounts you sign in to with Apple (passkeys later), each account's devices, where they are, and which keys Kanna's relay admits. It holds no traffic and no secret of yours: your machines talk to each other directly or through [a relay](cloud-relays.md), end to end encrypted. Its first use is signing in on several machines and the phone so they pair themselves; making VMs for tasks comes later (§9).

It runs as a Cloudflare Worker, with D1 for its tables and Durable Objects where something must happen in one place, reached over HTTPS from anywhere. Relays can't run there, so they stay on a host of their own and ask the Worker who they admit.

## Contents

1. [Cloud architecture](#1-cloud-architecture)
2. [Talking to the service](#2-talking-to-the-service)
3. [Accounts and devices](#3-accounts-and-devices)
4. [Storage](#4-storage)
5. [Apple](#5-apple)
6. [Channels, secrets and deploying](#6-channels-secrets-and-deploying)
7. [Testing without Cloudflare](#7-testing-without-cloudflare)
8. [Cost](#8-cost)
9. [Later: VMs for tasks](#9-later-vms-for-tasks)
10. [What of V1 and V2 survives](#10-what-of-v1-and-v2-survives)
11. [Decisions for the user](#11-decisions-for-the-user)
12. [Rejected](#12-rejected)

## 1. Cloud architecture

```mermaid
flowchart LR
    subgraph DEV["your devices"]
        direction TB
        PHONE["phone"]
        MAC["Mac daemon"]
        LINUX["Linux daemon"]
    end
    subgraph CF["Cloudflare"]
        W["Worker: cloud.kanna.build<br/>accounts · devices · directory · admit"]
        D1[("D1")]
        DO["Durable Objects<br/>per remote · per account"]
        W --- D1
        W --- DO
    end
    subgraph RH["relay host"]
        R["iroh-relay<br/>access.http"]
    end
    DEV -->|"sign in, the account's devices,<br/>where each device is<br/>(HTTPS, signed by the device key)"| W
    DEV <-.->|"terminals, tasks and files<br/>between your devices, when<br/>no direct path (iroh, encrypted)"| R
    R -->|"is this device on an account?<br/>asked as each one connects<br/>(HTTPS, relay token)"| W
```

Tailscale and iroh divide it the same way: a small control plane that only introduces keys, and relays that forward ciphertext ([Tailscale](https://tailscale.com/blog/how-tailscale-works): the coordination server and DERP; [iroh](https://docs.iroh.computer/concepts/relays): relays beside an HTTP discovery service). Tailscale's `derper --verify-client-url` asks an HTTP URL whether a node may connect, as iroh-relay's `access.http` asks the Worker here.

- **Workers can't be an iroh endpoint:** they take HTTP and WebSockets, and inbound TCP only through Spectrum, never UDP ([connect handler](https://developers.cloudflare.com/workers/runtime-apis/handlers/connect/)). So the service speaks HTTPS, and iroh stays between your devices.
- **The relay needs a real host** for its long-lived connections and UDP QUIC address discovery ([cloud relays §1](cloud-relays.md#1-the-relay-host)).

## 2. Talking to the service

- **HTTPS and JSON** to the channel's URL, compiled into each build (`https://cloud.kanna.build`, `https://cloud-staging.kanna.build`); TLS authenticates the service. A dev build also takes `cloud.service` from `~/.kanna-v4/config.json`, for a local Worker (§7).
- **Signed by the device key:** every request but the relay's carries `Kanna-Key` (the endpoint key, 64 hex digits), `Kanna-Time` (unix seconds), `Kanna-Nonce` (16 random bytes in hex) and `Kanna-Signature`, a hex Ed25519 signature by `device.key` over these lines: `kanna/cloud/1`, the method, the path with its query, the time, the nonce and the body's SHA-256 in hex. The Worker checks it with Web Crypto's `Ed25519` ([Web Crypto](https://developers.cloudflare.com/workers/runtime-apis/web-crypto/)), refuses a time more than two minutes off, and refuses a key and nonce it has seen (kept five minutes); the nonce lets one device make the same request twice in a second. Signing in and asking for a link code are signed too, by a key on no account yet, proving the device holds the key it names; everything else needs the key to be a device on an account. `cloud/worker/test/vectors.json` is one signed request, for the Rust side to check against. The daemon, the phone and a Linux machine all have a device key, so they sign alike; V1's separate account key goes.
- **On the daemon:** `kanna_net::worker` signs and sends each request on the machines' Tokio runtime with reqwest over rustls, checking certificates with the OS's verifier; its test checks the signature against `vectors.json`. `crates/kanna-daemon/src/cloud.rs` answers the CLI's `cloud` command: `join` asks for a link code (or, from the app, a start URL), `poll` asks whether it was confirmed, `finish` brings back an app sign-in's proof, `status` reads `/v1/account`, `leave` deletes this device, `app` takes the local app's key ([app keys](cloud-app-keys.md)). The daemon keeps no account secret: whether it's on an account is the Worker's answer, `signed_out` meaning no. `crates/kanna-build/cloud.json` holds each channel's URL: staging's names the staging Worker; production's stays empty, so production builds name no service, until its Worker is deployed.
- **Polling, then pushing:** a daemon tells the Worker where it is each minute (`/v1/where`: its home relay and addresses) and gets back the account's other devices, which the trust design turns into pairings; a daemon the Worker says is signed out stops until it joins. A WebSocket to the account's Durable Object, which tells each device at once when a device joins or leaves, is a later step; hibernating sockets cost nothing while idle ([WebSockets](https://developers.cloudflare.com/durable-objects/best-practices/websockets/)).

| Request | Does |
|---|---|
| `POST /v1/signin {provider, token, key, name, kind}` | the app's native sign-in (§3): the device key `key` joins the account the identity names, or makes it |
| `POST /v1/link {key, name, kind, app?, callback?}` | for a machine with no app: a user code and `https://cloud.kanna.build/link` to open in any browser; with `app`, a start URL for the app to open, and where the proof comes back: `kanna-cloud`, or with `callback: "https"`, `https://HOST/link/back`; the daemon's `cloud` `join` passes `app` and `callback` on from the Mac app |
| `POST /v1/link/poll` (signed) | `pending`, then the account once the code is confirmed in the browser |
| `POST /v1/link/cancel` (signed) | the device's code or app link is deleted, so it can't be confirmed afterwards |
| `POST /v1/link/finish` (signed) | an app's sign-in: the proof the page gave its browser joins the device |
| `GET /link`, `/link/apple` | the browser's page: sign in, see the device, confirm its code |
| `GET /v1/account` | the account, its devices (key, name, kind, since, approved by), where each last was |
| `POST /v1/where {relay, addrs, apps}` | where this device is now, and its apps' keys, each with the key's own signed claim ([app keys](cloud-app-keys.md)); answers with the others', and `apps_refused` |
| `DELETE /v1/devices/KEY` | a device leaves, or another device of the account removes it |
| `POST /v1/relay/admit` | the relay's check (§3); `200 true` or `403` |

How the account's device list becomes pairings on each daemon is [signing in pairs your devices](cloud-pairing.md): a daemon trusts a device on its account once it has checked, itself, the proof that came with the device's sign-in, Apple's signed token or later a passkey's signature, tied to the device's key (§11, item 7). The Worker carries that proof and can't forge it, so it can't add a device by itself.

## 3. Accounts and devices

- **An account is an identity:** `apple:SUB`, Apple's user ID for Kanna's team, which is stable; an identity belongs to one account. A passkey is a second way into the same account, or an account's only one ([passkeys](cloud-passkeys.md)). Kanna keeps no password and needs no email address, though it may keep the one the provider gives, for receipts later.
- **On the phone, with Apple:** Sign in with Apple through AuthenticationServices gives an identity token signed by Apple, which the phone sends to `/v1/signin`. The Worker checks its signature against Apple's published keys, its issuer, audience (the app's bundle ID, which each Worker lists for its own channel: §5), expiry and nonce. The nonce is the SHA-256 of the device key and a random value, so the token can't be replayed for another key.
- **On the Mac:** the app signs in with Apple in your default browser by a code, as a machine with no app does, and with passkeys natively ([signing in on the Mac](cloud-mac-sign-in.md), 15 Dec 2026). Until then it used the Worker's app links, which stay: the app asks `/v1/link` with its device key and `"app": true`, and gets a start URL holding a one-time ticket, with no code. It opens that URL in `ASWebAuthenticationSession`, with `with=apple` to go straight to Apple's page. Once you've signed in, the page redirects with a one-time proof, which the session catches, and the app sends the proof to `/v1/link/finish`, signed with the same device key, which joins it. There is no code to compare and no device to confirm: a start link someone else sends you ends with the proof in your browser, and only their key can finish their link. So the proof has to come back where only Kanna can catch it. An app asks with `"callback": "https"` and gets it on `https://HOST/link/back?proof=P`: an https callback in `ASWebAuthenticationSession` is caught only by an app the domain names in its `apple-app-site-association` (`webcredentials`: the phone's `build.kanna.app` and `build.kanna.app.dev`, Kanna's `dev.kanna.app` and Kanna Staging's `dev.kanna.app.staging`, which the Worker serves), and each app has `webcredentials:` for both Workers in its Associated Domains. Opened anywhere else, `/link/back` only says to close it. The Mac app asks for https when it's signed with Associated Domains, which it reads from its own signature: Kanna and Kanna Staging have App IDs with Associated Domains and a Developer ID provisioning profile each, which `scripts/mac-profiles.sh` makes through the App Store Connect API into `~/.kanna/developer/profiles/BUNDLE.provisionprofile` (made 14 Dec 2026; they last as long as the Developer ID certificate, to 1 Feb 2027). `release.sh` refuses to start without the channel's profile (made for its Developer ID certificate, allowing Associated Domains, not expired), embeds it as `Contents/embedded.provisionprofile`, and signs the app with `KannaCloud.entitlements` plus the profile's App ID and team. Such an app refuses any callback that isn't https on a domain it's signed for. A dev build has no profile (a task's build has a bundle ID of its own, and a wildcard App ID can't have Associated Domains), so it still comes back on `kanna-cloud://joined?proof=P`, a custom scheme any app on that Mac could claim; the Worker keeps that callback for it and for callers that don't ask. An app link can't be entered by its code, and its sign-in can't be confirmed on the page. Sign in with Apple inside the Mac app isn't open to a Developer ID app, and its passkeys are native: [signing in on the Mac](cloud-mac-sign-in.md).
- **Where:** the phone's Machines tab has a Kanna Cloud card (`apps/kanna-ios/Kanna/Cloud.swift`): sign in, the account's devices, sign this phone out. Its requests are signed in Rust by `kanna_phone_cloud`, with `kanna_net::worker` as on the daemon. The phone signs in with the key it pairs with, so it signs in once paired; pairing again makes a new key, which signs in again (task-37946141 keeps the phone's key across pairings). The Mac app's Machines page has a Kanna Cloud section (`apps/kanna/Sources/Kanna/Windows/CloudSignIn.swift`) that runs the daemon's `cloud` actions, as `kanna cloud` does; `kanna cloud join` still prints a code, as on a machine with no app. Each of the phone's apps signs in to its channel's Worker (§5), which `release-ios.sh` passes in from `cloud.json`. A build that names no Worker shows no Kanna Cloud card or section.
- **On a machine with no app:** `kanna cloud join` on Linux, or a Mac's CLI with no app, shows a code (eight letters, `WDJB-MJHT`, from RFC 8628's alphabet) and a URL. In any browser, on the phone say, you sign in with Apple, see the device's name, kind, approximate place and time, and confirm. The device polls until then. Codes last 10 minutes. Showing the device before confirming is what stops a code someone else sent you from adding their machine. Typing the code sets a cookie in that browser, and only that browser can sign in for the code and confirm it: someone who typed their own device's code can't send you a sign-in link that, once you sign in, lets them press Add on your account. Typing the code again in another browser moves it there and forgets any sign-in made for it, so it can't take over yours. Saving a sign-in and confirming are each a write conditional on the link still being bound to the browser that started them, so one that finishes after the code moved is dropped. Apple returns its sign-in by a cross-site POST, which carries no `SameSite=Lax` cookie, so Apple's nonce is the cookie's hash and a Continue button carries the token back within the site.
- **Limits:** a wrong link code costs its remote (an IPv4 address or an IPv6 /64); 10 in an hour locks the remote out for an hour, counted exactly in a Durable Object (`Remote`). A WAF rate-limiting rule on the sign-in paths per IP, and the Rate Limiting binding on every request per key, shed floods first; both are per location and approximate ([rate limit](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)). Guessing passwords, lockouts and second factors are Apple's.
- **A device joining is announced:** the account's other devices are told at their next poll (at once, once they're pushed to), and the Mac and the phone show it with its name, kind, approximate place and time, and a Remove button. Removing it takes it off the account and Kanna's relay. Kanna sends no mail; a notice by mail waits until it has a reason to send mail.
- **Devices:** an account holds device keys, each with a name, a kind (`mac`, `linux`, `phone`) and what approved it (the identity signed in, for now). A device joining or leaving is one D1 batch, which is a transaction; a key is on one account at most, and signing in with another account's identity is refused (`other_account`) until it leaves.
- **The relay's check:** the relay POSTs with `X-Iroh-Endpoint-Id` and the relay's bearer token; the Worker answers `true` for a device on any account, an app key that signed for a device on an account in the last 30 days ([app keys](cloud-app-keys.md): 8 a device at most, and never on the device's word alone), and, once there are VMs for tasks, a VM that exists. One indexed D1 read a connection.

## 4. Storage

| D1 table | Holds |
|---|---|
| `accounts` | id, made |
| `identities` | provider, subject, account, email if given |
| `links` | user code hash, device key, name, kind, expires, confirmed account |
| `devices` | key, account, name, kind, approved_by, since, last_seen, relay, addrs |
| `apps` | app key, device, seen: when the key last signed for the device ([app keys](cloud-app-keys.md)) |
| `seen_signatures` | signature hash, expires |

| Durable Object | One per | Does |
|---|---|---|
| `Remote` | IP or IPv6 /64 | wrong link codes and lockout |
| `Account` | account | later: pushes device changes to the account's devices over WebSockets |

D1 is one single-threaded database per channel, 10 GB at most ([limits](https://developers.cloudflare.com/d1/platform/limits/)): ample for accounts and devices. The Durable Objects use SQLite storage, which the Free plan has too.

## 5. Apple

- **Apple:** Kanna's Developer team already exists. Apple gives a person the same user ID only within one group of App IDs and Services IDs, so Kanna has one group, whose primary App ID is the phone's production app, `build.kanna.app`. The phone has an app per channel, each signing in to its channel's Worker ([iPhone release §1](ios-release.md#1-decisions)): *Kanna* (`build.kanna.app`) to production's, *Kanna Staging* (`build.kanna.app.staging`) and the Debug build *Kanna Dev* (`build.kanna.app.dev`) to staging's. A Worker takes Apple's tokens only from its own channel's apps (`audiences` in `cloudflare.config.ts`), and both serve one `apple-app-site-association` naming every app. The link page signs in with a Services ID per channel in that group, `build.kanna.cloud.staging` (decided 12 Dec 2026) and later `build.kanna.cloud`, its return URL `/link/apple` on the Worker; Apple posts back an identity token, which the Worker checks with the Services ID as its audience. The staging and Debug App IDs belong in the group too, so every build gets the same Apple user ID; Xcode gives a new App ID Sign in with Apple as a primary of its own, so each is grouped under `build.kanna.app` by hand in the Developer portal ([iPhone release §8](ios-release.md#8-who-does-what)). The Debug build was `dev.kanna.phone` until 15 Dec 2026; `kanna.dev` isn't Kanna's domain. The Mac apps sign in with Apple on the link page (§3), so their App IDs, `dev.kanna.app` and `dev.kanna.app.staging`, have only Associated Domains, for the https callback, and aren't in the group.
- **GitHub, dropped** (13 Dec 2026): GitHub gives the Worker an access token, not a statement it signed, so your other devices couldn't check a GitHub sign-in for themselves (§11, item 7). It was built and tried on staging, then removed: its OAuth app "Kanna Cloud (staging)" can be deleted.
- **Passkeys:** a WebAuthn credential on the account, synced by iCloud Keychain or a password manager, used natively on the phone and on the link page beside Apple; an account can start with one, and a device on the account adds more. Its signature over a challenge holding the device's key is the proof your devices check ([passkeys](cloud-passkeys.md)).

## 6. Channels, secrets and deploying

- **Code:** TypeScript in `cloud/worker/`, the Worker's first-class language with D1 and Durable Objects; tests with Vitest in the Workers runtime. Signature checks share test vectors with `kanna-net`, so the Rust and TypeScript sides agree byte for byte.
- **Tooling:** Cloudflare's `cf` CLI (1.1, [docs](https://developers.cloudflare.com/cf/)), with the Worker's bindings in a typed `cloudflare.config.ts` ([config](https://developers.cloudflare.com/cf/projects/cloudflare-config/)); Wrangler is its fallback. `cf` also reaches the rest of Cloudflare's API, the zone's DNS included.
- **Channels:** staging and production are separate Workers (`kanna-cloud-staging`, `kanna-cloud`), each with its own D1 database, Durable Object namespaces, route and secrets: `cloudflare.config.ts` returns one per `cf --mode staging|production`. With no mode it is `kanna-cloud-dev`, which is only ever run locally (§7).
- **Secrets,** per channel: `RELAY_TOKEN`, shared with the relay host; set with `cf`, and locally in `.dev.vars`, which git ignores. Apple's audiences (the apps' bundle IDs) and the Services ID are plain vars in `cloudflare.config.ts`, per channel; an empty Services ID leaves the link page without Apple. Checking Apple's identity tokens needs no secret of Kanna's; a Sign in with Apple key (`.p8`) is needed only to revoke Apple's tokens when an account is deleted, which comes with deleting accounts.
- **Deploying:** `scripts/cloud/deploy-worker.sh staging|production [--dry-run]` runs the Worker's tests, applies the D1 migrations, then `cf deploy --mode CHANNEL`, which makes the database the first time (`--provision`) and attaches the channel's custom domain (`domains` in `cloudflare.config.ts`). It needs your Cloudflare login, so you run it or approve it. `--dry-run` builds and checks the config without touching Cloudflare. A new Worker gets its first secrets from a file at its first deploy (`TEST_PROVIDER=off`, a random `RELAY_TOKEN`), as Cloudflare requires; migrations go to the database by its ID, looked up by name. **Staging is deployed** (12 Dec 2026) at `https://cloud-staging.kanna.build`, signing in with Apple (Services ID `build.kanna.cloud.staging`). A machine joined it by Apple sign-in, and on 12 Dec by GitHub's before GitHub was dropped, and each time was let into Kanna's staging relay ([relays §6](cloud-relays.md#6-tested)). Production isn't deployed. `scripts/cloud/node.sh` is the Node check it shares with `dev-worker.sh`.

## 7. Testing without Cloudflare

The Worker itself runs locally: `scripts/cloud/dev-worker.sh [--port 8790] [--state DIR] [--reset]` installs its packages, applies the migrations to a local D1 database under `cloud/worker/.cloudflare/state` (or `DIR`), and runs `cf dev`, which runs it in workerd with local D1 and SQLite Durable Objects ([develop, build and deploy](https://developers.cloudflare.com/cf/projects/)); `/cdn-cgi/local/explorer` browses their tables while debugging. It needs no Cloudflare account. Apple is stood in for by a `test` provider: any name is an identity, `test:NAME`, from `/v1/signin` with `{"provider": "test", "token": NAME}` or from a form on the link page. It answers only when `TEST_PROVIDER` is `on`, which only `.dev.vars` and the tests set, and only on `localhost` or `127.0.0.1`, which a deployed Worker never is. `cd cloud/worker && npx vp test run` runs the Worker's own tests in workerd ([Vitest integration](https://developers.cloudflare.com/workers/testing/vitest-integration/)). The e2e scenario `cloud_join` (`scripts/e2e/cloud.sh`) starts it on a free port with a database of its own and points the private instance's `cloud.service` at it, then joins, confirms in a stand-in browser (curl with a cookie jar), checks the account, and leaves. `cloud_app` runs the app too: its Machines page offers signing in; the app's path (a start URL, the sign-in page, the `kanna-cloud://` proof, `finish`) joins the machine; and the page then shows the account. `cloud_app` doesn't open `ASWebAuthenticationSession`: the scenario plays the sheet's part itself, so nothing in it runs the app's completion handler. That gap let Kanna Staging 4.2.0-staging.1 crash at the first sign-in from a released build: the handler was a closure written in a main-actor class, which Swift 6 checks on entry, and AuthenticationServices calls it on an XPC reply queue. The sheet is now `WebSignIn` (`apps/kanna/Sources/KannaSignIn`), whose handler is `@Sendable` and hops to the main actor, and `KannaSignInTests` covers it: it gives a real `ASWebAuthenticationSession` the app's handler and ends the session from a background queue, through the private `_endSessionWithCallbackURL:error:` that the system itself ends it with, for a page that came back, a cancel and an error. The test fails, by name, if a macOS drops that selector. Still tried only by hand: the sheet opening over the window, the real page in it, the Associated Domains callback, and the phone's sign-in. On 13 Dec 2026 a Debug phone joined staging with Apple, natively, and with GitHub, straight to GitHub's page and back on `/link/back`, before GitHub was dropped; no Mac had signed in through the sheet before the crash. The phone is built in Swift 5 mode, which doesn't add that check to closures; its passkey sheet's delegate hops to the main actor rather than assuming it is called there. It tests the real code, and needs Node and `cf` as the app's build needs Xcode. A second implementation in Rust as a double was rejected: it would drift.

## 8. Cost

| | Monthly |
|---|---|
| Workers Paid | $5: 10M requests, D1's 25B reads and 50M writes, 1M Durable Object requests ([pricing](https://developers.cloudflare.com/workers/platform/pricing/)) |
| Apple | nothing beyond the Apple Developer Program Kanna already has |
| The relay host | the e2-micro as now, within GCP's free tier except egress ([cloud relays](cloud-relays.md#1-the-relay-host)) |

A thousand devices polling each minute is 43M requests a month: past the included 10M, about $9 more at $0.30 a million. Pushing through the account's Durable Object replaces most of that before it matters.

## 9. Later: VMs for tasks

VMs for tasks, later. The Worker takes the request and keeps the records; each VM host runs `kanna-cloud host`, which dials out to the Worker (a WebSocket to the host's Durable Object) and runs only named steps (`provision`, `release`, `list`). That is option A of the decision V1 made ([V1 §6, C now, A later](#12-rejected)), and no host takes an inbound connection. Vouchers are signed by Cloud's key, kept as a Worker secret and pinned in builds; VMs join Kanna's relay, admitted while they exist.

## 10. What of V1 and V2 survives

| Commit | Signing in keeps | Moves to the Worker | Waits for VMs for tasks |
|---|---|---|---|
| V1 (`main`) | the CLI and app (`kanna cloud join`, `kanna cloud`), the daemon's poll | accounts and devices; the emailed code is dropped; `kanna-cloud serve` retires | provisioning, vouchers, `--cloud` |
| `caf89284` kanna-net | Kanna's relay as a fallback home (`set_cloud_relay`), `publication`, `learn`, app keys | — | `Vouched.relay` |
| `bbc2b986` kanna-cloud | — | the gate's admission rules and caps, the directory | VMs dial out once admitted; no door |
| `82222c14` daemon, app | the minute's poll, Kanna's relay as home | — | the VM's relay on vouch; the app's VM dial without your token |
| `298dbcc3` scripts, e2e | the relay host's deploy, minus the gate and the open relay | — | `check-egress.sh`, `deploy-service.sh`'s V2, e2e `cloud_task` |

**Dropped:** the iroh link to the service (`kanna_net::cloud::Service`, pins with a relay), the gate as a process, the service's open relay, and pairing by code through the directory (`pair_wait`, `pair_dial`, `kanna machine pair LETTERS-CODE`), which signing in replaces; manual pairing on the LAN or with `--peer` stays for people with no account.

**Two branches:** `cloud-v2-vms` keeps V2 whole as the starting point for VMs for tasks; signing in is built on `cloud-sign-in`, from main, with only the first column, so it merges without VM code. It also removes V1's VM code from main: `crates/kanna-cloud`, vouchers and tenancy in `kanna-net`, the daemon's Cloud tasks, `--cloud`, the app's VM rows, V1's scripts in `scripts/cloud/` and e2e `cloud_task`; VMs for tasks bring them back from `cloud-v2-vms`.

## 11. Decisions for the user

1. **The domain:** `kanna.build`'s DNS moves from GoDaddy to Cloudflare (free plan), for `cloud.kanna.build` and `cloud-staging.kanna.build`. **Decided** by the user, 10 Dec 2026.
2. **Sign-in:** Apple and GitHub, passkeys later. **Decided** by the user, 10 Dec 2026. **Changed** 13 Dec 2026: Apple, then passkeys; GitHub dropped, since its sign-in can't be checked by your devices (item 7). Passkeys built on `cloud-passkeys` ([passkeys](cloud-passkeys.md)), with accounts made by a passkey alone (decided 14 Dec 2026).
3. **The relay host:** the e2-micro in Iowa, for now ([cloud relays §1](cloud-relays.md#1-the-relay-host)). **Decided** by the user, 10 Dec 2026.
4. **Pairing by code through the directory:** dropped, as signing in replaces it (§10).
5. **The design:** approved by the user, 11 Dec 2026, with a Worker you can run locally as the first thing built (§7).
6. **Which Worker Kanna Staging uses:** staging's, on the Mac and on the phone. The phone gets a staging app of its own, `build.kanna.app.staging` (*Kanna Staging*): installed on the paired phone from the Mac that releases a candidate and never sent to Apple (decided 15 Dec 2026, in place of TestFlight's internal testing), signing in to staging's Worker. A candidate's production app, `build.kanna.app`, is archived from the same commit when it's promoted ([iPhone release](ios-release.md)). The two apps sit side by side on one phone. Its cost: the build that soaked isn't the binary submitted, and the phone has to be near that Mac to get a candidate. **Decided** by the user, 14 Dec 2026. Not chosen: Kanna Staging on production's Worker too.
7. **Signing in pairs your devices** (task-3f28): automatic, with no approval step, but the Worker can't add a device by itself. A device's sign-in comes with proof signed by someone other than the Worker and tied to the device's key: Apple's identity token, its nonce made from the key (the link page's nonce has to be made from the device's key too, not only the browser's), and later a passkey's signature over a challenge holding the key. Each daemon learns the account's Apple user ID (and passkeys) from its own sign-in, and trusts a new device only once it has checked that proof itself. Whoever controls the Worker or Kanna's Cloudflare account would also need your Apple account or passkey. Each join is still announced on your other devices, with a Remove button (§3). The one weak spot is a sign-in on the Worker's web page, which a Worker under someone else's control could serve to have you sign a bad machine's key; native sign-ins build the challenge in the app. **Decided** by the user, 13 Dec 2026: automatic trust, checked by each device (the first take, trusting whatever the Worker lists, is superseded).

## 12. Rejected

- **`kanna-cloud serve` at home (V1's option C):** one machine behind the home router, reachable only on the LAN or through relays, with sudo on r720-1; the user asked for a proper backend.
- **Units on the e2-micro beside the relay:** a hand-run server to patch and back up, and an internet-facing box that would hold accounts.
- **An iroh link to a Worker:** Workers take no UDP.
- **Emailed codes (V1):** whoever reads the mailbox signs in, codes can be phished, and the service needs a mail sender and its own lockouts.
- **Passwords:** a reset falls back to email anyway, reused passwords leak in from other sites, and holding their hashes, lockouts and second factors is Kanna's burden.
- **A token in builds for the relay:** it would be public; the relay asks the Worker about each key instead.
