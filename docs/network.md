# Hosting and finding matches on a LAN

Use the same game build and exported map on every machine. The host runs the simulation and assigns player slots. Joining clients send controls and receive game state. No client downloads a map, executable or shader from the host.

## Prepare the game

Run PowerShell 7 in the checkout root after [setup](../README.md#setup). Build the standalone executable with `cargo build --locked --release --bin origins`. Use your installed game files for the export. Add `-GameDir` to the export command for a custom Steam library.

| Machine | Export command |
| --- | --- |
| Multiplayer client or graphical host | `./tools/export_assets.ps1 -Map mp` |
| Dedicated multiplayer server | `./tools/export_assets.ps1 -Map mp -GameplayOnly` |
| Zombies host or client | `./tools/export_assets.ps1 -Map origins` |

`mp` requests every multiplayer zone, including DLC. Replace it with an installed zone such as `mp_raid` to limit the export. The gameplay-only MP path prepares match data and collision without client graphics. Zombies needs a full level export first. For other Zombies levels, select `tranzit`, `dierise` or `buried`.

## Host and join

Run one host command per port. These examples start unlisted servers, accessible by direct address.

```powershell
.\target\release\origins.exe --dedicated mp --map mp_raid --mode tdm --bots 4 --capacity 12 --bind 0.0.0.0:49760
.\target\release\origins.exe --dedicated zombies --map origins --capacity 4 --bind 0.0.0.0:49761
```

Use `--host` in place of `--dedicated mp` or `--dedicated zombies` to play on the host machine. To advertise in the LAN browser, add `--public` and use the default port 49760. A second server on a different port requires a direct address.

In multiplayer, `--capacity` includes the playing host and bots. When all seats are occupied, a joining player replaces a bot once their map and class are ready. Vacant seats refill up to the configured bot count.

In Zombies, joining reserves a seat while the map loads. The host spawns the survivor once the client reports that the level is ready. A dedicated server waits for the first survivor before starting round one.

Co-op survival supports shared doors and wall purchases of firearms and reserve ammo. Grenades and mines are unavailable in co-op. Solo Zombies keeps its equipment and quest systems.

Join from the game menu or use the command below with the host's LAN IP and chosen port. The client selects the host's game and map automatically.

```powershell
.\target\release\origins.exe --join 192.168.1.10:49761 --name Sam
```

To lock a match, run `$env:ORIGINS_MATCH_PASSWORD = Read-Host 'Match password' -MaskInput` before launching the host and each command-line client. Clear the temporary value afterwards with `Remove-Item Env:\ORIGINS_MATCH_PASSWORD`. Menu clients can enter the password when joining.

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

The [BRP network checks](../tools/mp_validator/README.md) start a dedicated host and independent clients on loopback. They exercise the actual game in a generated arena and need no installed maps.

```powershell
cargo build --locked --features dev-tools --bin origins
python tools/mp_validator/runner.py --arena --suite network
python tools/mp_validator/runner.py --arena --suite zombies coop_doors
```

The multiplayer checks cover discovery, admission, reconnects and replacing bots. To run them on Nuketown, export `mp_nuketown_2020` with at least the gameplay-only option and omit `--arena`.

The co-op checks cover controls, revives, shared door purchases, late joins and fresh sessions. To use an exported Origins map, replace `--arena` with `--map origins`. On a machine with graphics support, `python tools/mp_validator/runner.py --suite coop_render --map origins` captures the joining player's view of a teammate and a live walker.
