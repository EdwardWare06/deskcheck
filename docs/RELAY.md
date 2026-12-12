# The relay

Students normally connect straight to the instructor's computer over the
local network. That fails when:

- the campus Wi-Fi keeps devices from reaching each other (client isolation)
- students are on another network, such as eduroam or a phone hotspot

The relay fixes both. It's a small server that the instructor's computer and
the students' computers each reach over ordinary HTTPS, so it works on
networks that block VPNs and peer-to-peer tools.

## How it works

1. **The instructor's computer registers.** When the instructor hosts an
   exam, Deskcheck registers the join code with the relay and keeps that
   connection open.
2. **Students try both routes.** A student who enters the code tries the
   local network first. After about a second, Deskcheck also tries the relay,
   and uses whichever connects first.
3. **The relay passes traffic along.** It connects the two and forwards
   their traffic both ways. Students on the same network still connect
   directly, and both kinds of connection reach the same session.

The instructor's session screen shows whether the relay is connected.

## What the relay can see

Student and instructor encrypt everything end to end with a Noise handshake
(`NNpsk0`, keyed by the join code) before any exam data is sent. The relay
forwards only ciphertext, keeps nothing on disk, and forgets everything when
a connection closes.

The relay does know the join codes, because it routes by them. So someone in
control of the relay could actively pretend to be the instructor's computer.
Passively recording traffic gets them nothing. Run the relay yourself, or on
a department server, rather than trusting a stranger's.

## Running one

It's a single binary with no database, and it needs:

- about 20 MB of memory and very little CPU
- a public HTTPS address

**Run exactly one copy.** Its state lives in memory, so copies behind a load
balancer wouldn't find each other's hosts.

### With Docker

From the repository root:

```sh
docker build -f crates/relay/Dockerfile -t deskcheck-relay .
docker run -d --restart unless-stopped -p 8080:8080 deskcheck-relay
```

Any container host that gives you HTTPS works the same way. Build from
`crates/relay/Dockerfile` with the repository root as the build context, and
send HTTPS traffic to port 8080. Connections stay open for the whole exam, so
turn off any scale-to-zero or idle-shutdown setting.

### On a Linux server

```sh
cargo build --release -p deskcheck-relay --features server
./target/release/deskcheck-relay --listen 127.0.0.1:8080
```

Then put HTTPS in front of it. With [Caddy](https://caddyserver.com), which
gets a certificate on its own, the whole `Caddyfile` is:

```
relay.example.edu {
    reverse_proxy localhost:8080
}
```

### Settings

| Variable | Meaning |
|---|---|
| `PORT` | The port to listen on, when `--listen` isn't given. Default `8080`. |
| `DESKCHECK_RELAY_TOKEN` | If set, only instructors' computers that know this token can register exams. Students never need it. |
| `RUST_LOG` | Logging, e.g. `info` (default) or `debug`. Logs never contain exam content. |

Check that it's up: `https://relay.example.edu/healthz` answers `ok`.

## Pointing Deskcheck at it

Release builds read the relay address at build time, so nobody has to type
it. In the GitHub repository settings:

1. Under **Secrets and variables → Actions → Variables**, add
   `DESKCHECK_RELAY_URL`, e.g. `https://relay.example.edu`.
2. If the relay has a token, add it under **Secrets** as
   `DESKCHECK_RELAY_TOKEN`. It's built into the app, so it keeps strangers
   from registering exams, but it isn't a secret from your students.
3. Publish a release. Builds from then on use the relay.

Without a build-time address, you can still use a relay:

- **Run the app with `DESKCHECK_RELAY_URL` set.** This also overrides the
  built-in address.
- **Have students type the address.** It goes under "Can't connect?" on
  their join screen (`https://relay.example.edu`). The instructor's computer
  still needs the variable.

If the relay is unreachable or turns the instructor's computer away, hosting
continues on the local network, and the session screen says so.

## Talking to IT

The relay uses ordinary HTTPS on port 443 to one hostname. If the campus
filters traffic, ask IT to allow that hostname. It doesn't need UDP, other
ports, or anything that looks like a VPN.
