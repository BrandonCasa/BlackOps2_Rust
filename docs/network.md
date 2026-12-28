# Hosting and finding matches on a LAN

Use the same game build and exported map on every machine. The host runs the simulation and assigns player slots. Joining clients send controls and receive game state. No client downloads a map, executable or shader from the host.

## Host visibility

- For local testing, bind to `127.0.0.1`. Other computers cannot join a loopback listener.
- To play on a trusted LAN, listen on `0.0.0.0` and give friends the machine's LAN address. Use that address when connecting. The default game port is `49760/TCP`.
- Public hosts also listen on the same port over UDP. The browser probes loopback and the local IPv4 broadcast address every two seconds. Listings expire after six seconds. If discovery is blocked by the network, join directly using the host address and port.
- Private hosts only accept direct connections. If a private game needs access control, set a lobby password as well. Hiding the listing alone does not restrict who can join.
- Automatic matchmaking considers public hosts in the chosen game and mode with a free human slot and no password. It prefers lower response times, then games with more players.
- Dedicated hosts have no local player. A host playing on the same instance occupies the first slot. Multiplayer supports up to 18 human slots and Zombies up to four. Bots do not reserve a network slot.

## Trust boundary

Keep the game on trusted networks. The password check uses a per-connection random challenge with a keyed BLAKE3 response. The password is absent from both advertisements and game packets. Players use local display names. Traffic is unencrypted, the host has no verified identity and a lobby password does not protect against an untrusted network. Use a fresh, unique password and avoid opening the listener to the public internet.

## Verification

Run `cargo test --locked --lib multiplayer::network` to test discovery, joining, slot ownership, password and capacity checks, client input, state replication and disconnect handling over loopback. These tests exercise the transport independently of game rendering and map exports.
