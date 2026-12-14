# Kanna Cloud: App Keys on the Relay

**Status:** built (14 Dec 2026), after a security review of `557dfa49` · **Part of:** [the service](cloud-service.md) · **Beside:** [relays §2](cloud-relays.md#2-who-it-admits), [identity §1](machine-identity.md#1-keys) · **Tests:** `cloud/worker/test/apps.test.ts`, `kanna-net` `app_claim`, `kanna-daemon` `cloud`

Kanna.app has an iroh endpoint key of its own beside its daemon's `device.key` ([identity §1](machine-identity.md#1-keys)). Signing in puts the device's key on the account, which Kanna's relay admits; the app dials your other machines from its own key, so the relay has to admit that too. The device reports it to the service, and the service takes it only with a **claim**: the app key's own signature naming the device.

## 1. The claim

```mermaid
sequenceDiagram
    participant A as Kanna.app (app key)
    participant D as its daemon (device key)
    participant W as the Worker
    participant R as Kanna's relay
    A->>D: cloud {action: app, claim}, each hour
    D->>D: checks the signature names this device
    D->>W: POST /v1/where {relay, addrs, apps: [claim]}, signed by the device key
    W->>W: checks each claim, stores key, device, time
    W-->>D: the account's devices, apps_refused
    A->>R: connects with the app key
    R->>W: POST /v1/relay/admit
    W-->>R: true for 30 days after the claim's time
```

- **What is signed:** the lines `kanna/cloud/1/app`, the app key, the device key and the time (unix seconds), by the app's key (Ed25519, hex). On the wire it is `{key, time, signature}`. `cloud/worker/test/app-vectors.json` is one claim, which the Worker's tests and `kanna-net`'s both check.
- **Why the app signs:** a device's word alone would let any signed-in device put any key on the relay, or register someone else's app key first so its real report was dropped. The device's own request signature shows which device reports; the claim shows the key's holder chose that device.
- **The time is the registration's age:** the relay admits the key for 30 days after the time the app signed, however often the device repeats the claim. The Worker refuses a time more than two minutes ahead or 30 days old.

## 2. What the Worker refuses

A malformed `apps` (more than 8 entries, or an entry that isn't `{key, time, signature}`) fails the request with `400 bad_request`. Anything else is refused per key: the report of where the device is still counts, and the reply's `apps_refused` lists `{key, error, message}`.

| `error` | When |
|---|---|
| `app_unproven` | the signature isn't the key's, or names another device or time |
| `app_clock`, `app_stale` | the time is ahead of now, or more than 30 days old |
| `app_is_device` | the key is the reporting device's own |
| `too_many_apps` | the device already has 8 app keys registered; lapsed ones don't count and are deleted |
| `app_moved` | the key signed more recently for another device of the same account, which keeps it |
| `app_elsewhere` | the key is registered to a device on another account; that stands until it lapses or that device leaves its account |

- **Between one account's devices** the newest claim wins, so an instance moved to another Mac takes its app key along.
- **Across accounts** nothing moves while a registration is live. Only the key's holder can have made either claim, so this is one app signed in on two accounts, and it is told.
- **A device leaving** its account deletes its app keys.

## 3. On the Mac

- **The app** signs a claim for its daemon's key at launch and each hour (`kanna_machines_claim`, `Links.swift`) and hands it to the daemon: `cloud {action: "app", claim}`, which only the machine's own app may call (`local_only` from another machine).
- **The daemon** checks the claim itself, holds the newest per key (8 at most, in memory), and sends them in each `/v1/where`; a new one is reported at once. It logs what `apps_refused` says when that changes, and `kanna cloud` shows it.
- **The phone** has no app key: its one key is a device on the account.

## 4. Rejected

- **The device's certificate of the app** ([identity §1](machine-identity.md#1-keys)) as the proof: it is the device vouching for a key, which is the word-alone problem again.
- **First owner wins, silently:** what `557dfa49` did; a squatter's row locked the real app out once it lapsed.
- **Failing the whole `/v1/where`** for one refused key: the device would stop reporting where it is and stop hearing of the account's devices.
