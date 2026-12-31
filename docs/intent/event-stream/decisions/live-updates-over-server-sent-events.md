---
node: event-stream
---

# Decision: live updates are Server-Sent Events behind the Bearer check

## Context

A dashboard watching many sessions needs to hear about changes as they happen. The daemon already serves an HTTP API in which every endpoint requires `Authorization: Bearer <key>`, so the question is which transport carries the live updates and how a client of it proves it holds the key.

Browsers make the two halves of that question one. A page cannot set request headers on a `WebSocket`, nor on an `EventSource`, the browser's built-in reader for Server-Sent Events. It can set them on `fetch`. A transport that a page can only open without headers needs the key to travel some other way, and needs its own admission rule to make that other way safe.

Updates travel in one direction, from daemon to client. Everything a client can ask of the daemon already has a REST endpoint, and the HLD rules out orchestration. No option needs a channel from client to daemon.

Getting this wrong exposes the key. It is the only thing between other local accounts, or a network when the daemon is bound beyond loopback, and every endpoint the daemon has.

## Decision Elements

**Where the key travels: major.** Turns on the *local-only by default, and enforce it* tenet. A key in a header stays out of access logs, browser history and copied links. A key in a URL lands in all three, and on a non-loopback bind it can be captured in transit along with everything else.

**Number of admission rules: major.** Turns on the same tenet's second half. A rule is only enforcement while it is wired up correctly. A rule that applies to one endpoint has to be kept correct separately, and its failure looks like normal service.

**Delay before a client sees a change: moderate.** The HLD's goal is that consumers follow state in real time.

**Effort for a client: moderate.** This covers what a browser page, and a person with `curl`, must do to read the updates, including reconnecting.

**Cost at shutdown: minor.** The daemon stops by letting open requests finish. A transport that is a request which never finishes has to be ended deliberately.

## Options in the Domain

### A. WebSocket, key in the URL, refused on non-loopback binds

`GET /ws?token=<key>` upgrades to a WebSocket. The endpoint sits outside the Bearer middleware and checks the query parameter itself. Because the key is in the URL, the endpoint answers `403` whenever the daemon is bound to a non-loopback address, which requires the router to be told the address the listener uses.

- **Where the key travels: weak.** It is in the URL. The loopback rule keeps it off the network but not out of logs and history.
- **Admission rules: weak.** There are two beyond the Bearer check, a separate key comparison and a bind-address rule. The second depends on the daemon passing its real address to the router, and nothing visible fails when it does not.
- **Delay: strong.** Changes are pushed as they happen.
- **Client effort: strong.** `new WebSocket(url)` delivers whole messages, though reconnecting is the client's job. `curl` cannot read it usefully.
- **Shutdown: strong.** An upgraded connection is no longer an open request, so it does not hold the daemon open.

### B. WebSocket, key sent as the first message

The upgrade is accepted from anyone, and the client's first message must be the key. The daemon closes the socket if it is wrong or does not arrive in time.

- **Where the key travels: strong.** It is in the body of a message, not in the URL.
- **Admission rules: weak.** The endpoint has its own handshake, with a timeout and a limit on unauthenticated sockets to get right, all outside the Bearer check.
- **Delay: strong.** Changes are pushed as they happen.
- **Client effort: partial.** Every client implements the handshake. A wrong key shows up as a close code, not a `401`.
- **Shutdown: strong.** As in A.

### C. Server-Sent Events behind the Bearer check, read with `fetch`

`GET /events` is an ordinary authenticated request whose response is `text/event-stream` and stays open. Browser clients open it with `fetch` and read `response.body` as a stream. `EventSource` cannot be used, because it cannot send the header.

- **Where the key travels: strong.** It is in the `Authorization` header, as for every other endpoint.
- **Admission rules: strong.** There are none of its own. The middleware that guards the REST endpoints guards this one, on any bind address.
- **Delay: strong.** Changes are pushed as they happen.
- **Client effort: partial.** A page has to split the stream into events itself, or use a small library, and has to do its own reconnecting, because both conveniences belong to `EventSource`. A wrong key is a plain `401`. `curl -N` with the header shows the stream as readable text.
- **Shutdown: weak.** The response is an open request for as long as the client stays connected, so the daemon must end it when told to stop.

### D. Clients poll `GET /status`

There is no live endpoint. A client that wants live updates requests `/status` on a timer and compares each answer with the last.

- **Where the key travels: strong.** It is in the header.
- **Admission rules: strong.** Nothing is added.
- **Delay: weak.** It is half the polling interval on average, and shortening the interval costs a preview read of every session's transcript on every request.
- **Client effort: weak.** Every client writes the comparison. Changes that come and go between two requests are missed.
- **Shutdown: strong.** There are no long-lived requests.

## Selection

**Option C: Server-Sent Events behind the Bearer check, read with `fetch`.**

The decision turns on *local-only by default, and enforce it*. C and D are the only options strong on both major criteria, and D gives up the real-time goal the endpoint exists for. A and B each protect the key with rules that belong to one endpoint, and A's bind rule can stop working without anyone noticing. C has nothing of its own to get wrong.

Its price is paid in two places:

- **Clients must not use `EventSource`.** This is a binding constraint, not advice. Supporting `EventSource` would mean accepting the key in the URL or a cookie, which brings back what this decision removes. A request to accept the key any other way is a request to reopen this decision.
- **The daemon must end open streams when it is told to stop.** Otherwise one connected dashboard would keep it from ever exiting.

Choosing C also forecloses sending anything from client to daemon over the stream. A future need for that belongs in a REST endpoint.
