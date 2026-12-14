# Kanna Cloud: Relays

**Status:** **proposed** (10 Dec 2026, for review), replacing the V2 design built on branch `cloud-v2-vms` (a gate process and an open relay for the service, §7) · **Part of:** [Kanna Cloud §7](kanna-cloud.md#7-directory-and-relays) · **Beside:** [the service](cloud-service.md) · **Builds on:** [your relay](remote-terminals.md#3-your-relay) · **Order:** [build order](machines-build-order.md#kanna-cloud)

Kanna's relay carries traffic between an account's devices when they can't reach each other directly, and, once there are VMs for tasks, between a device and its task's VM. It forwards ciphertext, and admits only keys [the service](cloud-service.md) knows, asking it about each one. It runs on a host of its own: a relay needs long-lived connections and UDP, which Cloudflare Workers can't serve.

## Contents

1. [The relay host](#1-the-relay-host)
2. [Who it admits](#2-who-it-admits)
3. [How devices use it](#3-how-devices-use-it)
4. [What a VM reaches](#4-what-a-vm-reaches)
5. [Deploying](#5-deploying)
6. [Tested](#6-tested)
7. [Rejected](#7-rejected)

## 1. The relay host

```mermaid
flowchart LR
    D1["a device"] -->|"a WebSocket over HTTPS,<br/>proving its key; inside it,<br/>end to end encrypted packets"| R["iroh-relay<br/>relay.kanna.build:8445 · UDP 7844"]
    D2["another device"] --> R
    R -->|"POST /v1/relay/admit<br/>X-Iroh-Endpoint-Id, bearer"| W["the service (Worker)"]
```

- **The host:** the e2-micro that already runs `relay.kanna.build`. Kanna's relay is an iroh-relay on it at TCP 8445, with UDP 7844 for QUIC address discovery, reusing the host's certificate.
- **One relay, not two** (decided 12 Dec 2026): the token relay already there ([your relay](remote-terminals.md#3-your-relay), 8444 and 7843) retires once your Macs, the Studio and the phone are signed in, since Kanna's relay then admits them all. An iroh-relay takes one admission rule, a shared token or asking the Worker, so keeping both would mean two processes for the same devices. Until then both run. Pointing a machine at a relay of your own with `kanna machine relay URL --token-file` stays, for people who run one.
- **It stays in Iowa for now** (the user, 10 Dec 2026): relayed from Japan a keystroke takes ~320 ms ([remote terminals §4](remote-terminals.md#4-echo-delay)), and most links go direct once hole punching works. More relays later are more hosts with the same config; iroh picks the nearest as home. Cloudflare has no host for it: Containers are reached only through a Worker, with no UDP.
- **Staging and production** each get their own relay port and bearer token, and ask their own channel's Worker.
- **The host holds** the TLS certificate and the bearer token for the Worker, and no account, key list or Cloud secret.

## 2. Who it admits

For each key that connects, iroh-relay's `access.http` POSTs to the Worker with `X-Iroh-Endpoint-Id` and a bearer token, and admits the key on `200 true` ([iroh-relay](https://docs.rs/iroh-relay/latest/iroh_relay/server/enum.Access.html)). Tailscale's `derper --verify-client-url` works the same way. The relay authenticates the key in its handshake, so the key alone is enough and no token ships in builds.

The Worker answers `true` for:

- a device on any account;
- an app key that signed, in the last 30 days, for a device on an account ([app keys](cloud-app-keys.md));
- once there are VMs for tasks, a VM that exists, from just before it dials out until it is released.

A removed device is refused at its next connection. Its open connection lasts until it drops, but its peers drop it from their pairings at once ([the service §3](cloud-service.md#3-accounts-and-devices)), so it reaches no one. If the relay can't reach the Worker, it refuses everyone. Devices on one LAN, or with a direct path, still reach each other.

## 3. How devices use it

- **A device with no relay of its own** makes Kanna's relay its home once signed in, and its peers learn that from the service's device list.
- **A device with your own relay** keeps it as home, and reaches others at Kanna's relay when it needs to.
- **iroh moves to a direct path** by itself when hole punching works.

## 4. What a VM reaches

This is for VMs for tasks. A VM's network is the tenant network of [how Kanna provisions §1](cloud-vms.md#1-the-host), enforced on the host for IPv4 and IPv6. It needs no rule for the relay.

| | Reaches |
|---|---|
| **Out, allowed** | any public address: Kanna's relay (TCP 8445, UDP 7844), UDP to a device's public address for a direct path, and git, packages and the agents' APIs |
| **Out, dropped** | private, link-local, multicast and reserved ranges: the LAN, the router, the iDRAC, the host, the bridge's gateway, other VMs, the host's Incus API |
| **In** | nothing: no ingress rule and no network forward, since the door is gone; replies to the VM's own flows pass as established |

`scripts/cloud/check-egress.sh`, run on a host, checks each row. It hasn't run on r720-1 yet.

## 5. Deploying

**Built:** `sudo scripts/machines/relay-setup.sh --cert FILE --key FILE --https-port 8445 --quic-port 7844 --name kanna-cloud-relay --admit https://cloud.kanna.build/v1/relay/admit --admit-token-file FILE` installs Kanna's relay as its own systemd unit beside yours, with the same binary, sandbox and certificate renewal; its config has `access.http` in place of the shared token. Staging is the same with its own name, ports, URL and token.

**Deploying it:** `scripts/cloud/deploy-relay.sh staging|production [--dry-run]` runs that on the host over `gcloud compute ssh`, with your relay's certificate (read from `kanna-relay.service`), production on TCP 8445 and UDP 7844, staging on 8446 and 7845. It keeps the host's bearer token or makes one, sets the same token as the Worker's `RELAY_TOKEN`, and opens the ports (firewall rule `kanna-cloud-relay-CHANNEL`, tag `kanna-relay`). It needs your gcloud and Cloudflare logins, and the Worker deployed first. `--dry-run` prints the steps. **Staging is deployed** (12 Dec 2026): `kanna-cloud-relay-staging` on TCP 8446 and UDP 7845 beside your relay, its token checked against the Worker (403 for a key on no account, 401 for a wrong token); production isn't.

## 6. Tested

The e2e scenario `cloud_relay` (`scripts/e2e/cloud.sh`) runs iroh-relay 1.4.1 in dev mode with `access.http` pointing at a local Worker ([the service §7](cloud-service.md#7-testing-without-cloudflare)), points a private instance at it, and checks that `kanna machine list` shows the relay refused while the machine is on no account, then connected once it joins. The binary is built once into `target/iroh-relay`.

On staging, by hand (12 Dec 2026): a private instance from a dev build, with `cloud.service` set to the staging Worker and its relay set to `https://relay.kanna.build:8446`, was refused (`not authorized`), joined by the user signing in on the link page, once with Apple and once with GitHub (since dropped), and each time was then let in (`connected`), reporting that relay and its addresses to the Worker. It left the account after each.

## 7. Rejected

- **The gate**, built on the branch: a process beside the relay that held the key list the service at home pushed to it. With the service hosted, the relay asks the service directly, which saves a process and a copy of the list.
- **An open relay for the service:** Macs reached the service through it. The service now speaks HTTPS.
- **A relay on Workers:** Workers have no UDP, and iroh-relay is a long-lived server.
- **n0's hosted relays:** possible later as extra regions, but their access control would need to call the Worker too.
