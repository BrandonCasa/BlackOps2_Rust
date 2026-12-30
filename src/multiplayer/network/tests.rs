use super::*;
use std::{
    io::Write,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    thread,
    time::Instant,
};

pub fn loopback() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 0).into()
}

pub(super) fn lobby() -> Lobby {
    Lobby {
        name: "After work".into(),
        map: "mp_raid".into(),
        mode: "tdm".into(),
        public: false,
        zombies: false,
        capacity: 4,
        bots: 2,
    }
}

pub fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(Instant::now() < deadline, "loopback connection timed out");
        thread::sleep(Duration::from_millis(1));
    }
}

pub fn connect(server: &mut Server, name: &str, password: &str) -> Client {
    let mut client =
        Client::connect(server.local_addr().unwrap(), name.into(), password.into()).unwrap();
    wait_until(|| {
        server.poll();
        client.poll();
        client.slot().is_some() || client.error().is_some()
    });
    client
}

pub fn listen_with_guest() -> (Server, Client) {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    server.reserve_host();
    let mut client = connect(&mut server, "Guest", "");
    assert_eq!(client.slot(), Some(1));
    // Consume the join and initial ping before testing immediate shutdown.
    assert!(client.send(&()));
    wait_until(|| {
        server.poll();
        server
            .drain::<()>()
            .any(|event| matches!(event, Event::Input { .. }))
    });
    (server, client)
}

#[test]
fn dedicated_authority_routes_each_input_and_replicates_one_snapshot_to_all_peers() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut a = connect(&mut server, "Alpha", "");
    let mut b = connect(&mut server, "Beta", "");
    assert_eq!((a.slot(), b.slot()), (Some(0), Some(1)));
    assert_eq!(a.lobby(), Some(server.lobby()));
    assert_eq!(b.lobby(), Some(server.lobby()));
    assert_eq!(server.players(), 2);
    assert_eq!(
        server.drain::<u32>().collect::<Vec<_>>(),
        [
            Event::Joined {
                slot: 0,
                name: "Alpha".into()
            },
            Event::Joined {
                slot: 1,
                name: "Beta".into()
            },
        ]
    );
    assert!(a.send(&3));
    assert!(b.send(&9));
    let mut inputs = [0u32; 2];
    wait_until(|| {
        server.poll();
        for event in server.drain::<u32>() {
            let Event::Input { slot, value } = event else {
                panic!("unexpected event");
            };
            inputs[slot as usize] = value;
        }
        inputs == [3, 9]
    });
    assert!(server.broadcast(&inputs));
    for client in [&mut a, &mut b] {
        wait_until(|| {
            client.poll();
            client.snapshot::<[u32; 2]>() == Some(inputs)
        });
        assert_eq!(client.snapshot::<[u32; 2]>(), None);
    }
}

#[test]
fn listen_server_reserves_local_slot_and_excludes_wrong_password_and_overflow() {
    let mut game = lobby();
    game.capacity = 2;
    let mut server = Server::bind(loopback(), game, "lan-only".into()).unwrap();
    server.reserve_host();
    server.reserve_host();
    assert!(!server.broadcast(&0));
    let rejected = connect(&mut server, "Visitor", "wrong");
    assert_eq!(rejected.error(), Some(Rejection::Password.message()));
    assert_eq!(rejected.slot(), None);
    assert_eq!(server.players(), 1);
    assert!(server.drain::<()>().next().is_none());
    let guest = connect(&mut server, "Friend", "lan-only");
    assert_eq!(guest.slot(), Some(1));
    assert!(server.broadcast(&1));
    let full = connect(&mut server, "Late", "lan-only");
    assert_eq!(full.error(), Some(Rejection::Full.message()));
    assert_eq!(server.players(), 2);
    assert_eq!(server.drain::<()>().count(), 1);
}

#[test]
fn four_player_zombies_lobby_uses_same_transport_and_capacity_limit() {
    let mut game = lobby();
    game.zombies = true;
    game.mode = "survival".into();
    game.map = "origins".into();
    game.bots = 0;
    let mut server = Server::bind(loopback(), game, String::new()).unwrap();
    let clients: Vec<_> = (0..4)
        .map(|id| connect(&mut server, &format!("Guest {id}"), ""))
        .collect();
    for (id, client) in clients.iter().enumerate() {
        assert_eq!(client.slot(), Some(id as u8));
        assert!(client.lobby().unwrap().zombies);
    }
    assert_eq!(server.players(), 4);
    assert_eq!(
        connect(&mut server, "Extra", "").error(),
        Some(Rejection::Full.message())
    );
}

#[test]
fn leaving_frees_slot_and_discards_old_inputs_before_reuse() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut old = connect(&mut server, "Old", "");
    assert_eq!(server.drain::<()>().count(), 1);
    assert!(old.send(&42));
    drop(old);
    wait_until(|| {
        server.poll();
        server.players() == 0
    });
    let new = connect(&mut server, "New", "");
    assert_eq!(new.slot(), Some(0));
    assert_eq!(
        server.drain::<u32>().collect::<Vec<_>>(),
        [
            Event::Left { slot: 0 },
            Event::Joined {
                slot: 0,
                name: "New".into()
            }
        ]
    );
}

#[test]
fn finished_matches_stop_listing_and_reject_late_joiners() {
    let mut game = lobby();
    game.public = true;
    let mut server = Server::bind(loopback(), game, String::new()).unwrap();
    let existing = connect(&mut server, "Playing", "");
    assert_eq!(existing.slot(), Some(0));
    let mut waiting = connect(&mut server, "Selecting", "");
    assert_eq!(waiting.slot(), Some(1));
    assert_eq!(server.drain::<()>().count(), 2);
    let mut pending = connect(&mut server, "Loading", "");
    assert_eq!(pending.slot(), Some(2));
    assert!(server.close_admission());
    assert!(!server.close_admission());
    server.reject_unspawned(1);
    wait_until(|| {
        pending.poll();
        waiting.poll();
        pending.error().is_some() && waiting.error().is_some()
    });
    assert_eq!(pending.error(), Some(Rejection::Finished.message()));
    assert_eq!(waiting.error(), Some(Rejection::Finished.message()));
    assert_eq!(server.drain::<()>().next(), Some(Event::Left { slot: 1 }));
    let _released = std::net::UdpSocket::bind(server.local_addr().unwrap()).unwrap();
    let rejected = connect(&mut server, "Waiting", "");
    assert_eq!(rejected.error(), Some(Rejection::Finished.message()));
    assert_eq!(server.players(), 1);
    assert_eq!(server.drain::<()>().count(), 0);
}

#[test]
fn server_shutdown_clears_session_and_prevents_stale_sends() {
    let (mut server, mut client) = listen_with_guest();
    assert!(server.broadcast(&1234));
    drop(server);
    wait_until(|| {
        client.poll();
        client.error().is_some()
    });
    assert!(client.lobby().is_none());
    assert!(client.slot().is_none());
    assert!(!client.send(&1));
    assert!(client.snapshot::<u32>().is_none());
    assert!(client.has_disconnected_snapshot());
    assert!(client.take_disconnected_snapshot::<String>().is_none());
    assert!(!client.has_disconnected_snapshot());
    assert!(client.take_disconnected_snapshot::<u32>().is_none());
}

#[test]
fn rejects_invalid_settings_names_and_remote_addresses_before_connecting() {
    let mut game = lobby();
    game.map = "../other".into();
    assert!(Server::bind(loopback(), game, String::new()).is_err());
    let mut game = lobby();
    game.capacity = 5;
    game.zombies = true;
    assert!(Server::bind(loopback(), game, String::new()).is_err());
    let mut game = lobby();
    game.capacity = 1;
    assert!(Server::bind(loopback(), game, String::new()).is_err());
    assert!(Server::bind(loopback(), lobby(), "x".repeat(129)).is_err());
    let addr = (Ipv4Addr::LOCALHOST, DEFAULT_PORT).into();
    for name in [" ", "bad\nname", &"x".repeat(MAX_NAME + 1)] {
        assert!(Client::connect(addr, name.into(), String::new()).is_err());
    }
    assert!(Client::connect(loopback(), "A".into(), String::new()).is_err());
}

#[test]
fn oversized_and_wrong_shape_messages_do_not_disrupt_next_input() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut client = connect(&mut server, "Player", "");
    assert_eq!(server.drain::<u32>().count(), 1);
    assert!(!client.send(&"x".repeat(channel::MAX_INPUT)));
    assert!(!server.broadcast(&"x".repeat(channel::MAX_SNAPSHOT)));
    assert!(client.send(&"unexpected"));
    assert!(client.send(&7u32));
    wait_until(|| {
        server.poll();
        server.drain::<u32>().next() == Some(Event::Input { slot: 0, value: 7 })
    });
    assert_eq!(server.players(), 1);
}

#[test]
fn a_partial_or_oversized_handshake_does_not_block_another_client() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut pending = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    pending.write_all(&[channel::JOIN, 0]).unwrap();
    server.poll();
    let guest = connect(&mut server, "Guest", "");
    assert_eq!(guest.slot(), Some(0));
    pending.write_all(&[0xff, 0xff, 0xff]).unwrap();
    server.poll();
    assert_eq!(server.players(), 1);
    assert_eq!(server.drain::<()>().count(), 1);
}

#[test]
fn bevy_plugin_pumps_connections_in_preupdate() {
    let server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let client =
        Client::connect(server.local_addr().unwrap(), "Local".into(), String::new()).unwrap();
    let mut app = App::new();
    app.insert_resource(server)
        .insert_resource(client)
        .add_plugins(NetworkPlugin);
    wait_until(|| {
        app.update();
        app.world().resource::<Client>().slot().is_some()
    });
    assert_eq!(app.world().resource::<Server>().players(), 1);
    assert!(app.world_mut().resource_mut::<Client>().send(&true));
    wait_until(|| {
        app.update();
        app.world_mut()
            .resource_mut::<Server>()
            .drain::<bool>()
            .any(|event| {
                event
                    == Event::Input {
                        slot: 0,
                        value: true,
                    }
            })
    });
}

#[test]
fn full_lobby_assigns_distinct_slots_and_flushes_a_large_world_frame() {
    let mut game = lobby();
    game.capacity = MAX_PLAYERS;
    let mut server = Server::bind(loopback(), game, String::new()).unwrap();
    let mut clients: Vec<_> = (0..MAX_PLAYERS)
        .map(|id| {
            Client::connect(
                server.local_addr().unwrap(),
                format!("Player {id}"),
                String::new(),
            )
            .unwrap()
        })
        .collect();
    wait_until(|| {
        server.poll();
        for client in &mut clients {
            client.poll();
            assert!(client.error().is_none(), "{:?}", client.error());
        }
        clients.iter().all(|c| c.slot().is_some())
    });
    let mut slots: Vec<_> = clients.iter().map(|c| c.slot().unwrap()).collect();
    slots.sort_unstable();
    assert_eq!(slots, (0..MAX_PLAYERS).collect::<Vec<_>>());
    assert_eq!(server.drain::<u32>().count(), MAX_PLAYERS as usize);
    let payload = "state ".repeat(16 * 1024);
    assert!(server.broadcast(&payload));
    let mut received = [false; MAX_PLAYERS as usize];
    wait_until(|| {
        server.poll();
        for client in &mut clients {
            client.poll();
            if let Some(snapshot) = client.snapshot::<String>() {
                assert_eq!(snapshot, payload);
                received[client.slot().unwrap() as usize] = true;
            }
        }
        received.iter().all(|ok| *ok)
    });
}

#[test]
fn a_loading_client_catches_up_without_delaying_active_players() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut loading = connect(&mut server, "Loading", "");
    let mut playing = connect(&mut server, "Playing", "");
    assert_eq!(server.drain::<()>().count(), 2);
    let payload = "world ".repeat(8192);
    // The loading client has finished admission but is not pumping the socket.
    // Keep sending more than a typical kernel buffer while its teammate plays.
    for frame in 0..64u32 {
        assert!(server.broadcast(&(frame, &payload)));
        wait_until(|| {
            server.poll();
            playing.poll();
            playing
                .snapshot::<(u32, String)>()
                .is_some_and(|(id, body)| {
                    assert_eq!(body, payload);
                    id == frame
                })
        });
        assert_eq!(server.players(), 2);
    }
    wait_until(|| {
        server.poll();
        loading.poll();
        loading
            .snapshot::<(u32, String)>()
            .is_some_and(|(id, body)| {
                assert_eq!(body, payload);
                id == 63
            })
    });
    assert!(loading.send(&true));
    wait_until(|| {
        server.poll();
        server.drain::<bool>().any(|event| {
            matches!(
                event,
                Event::Input {
                    slot: 0,
                    value: true
                }
            )
        })
    });
}

#[test]
fn press_and_release_arriving_together_remain_in_wire_order() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut client = connect(&mut server, "Guest", "");
    assert_eq!(server.drain::<bool>().count(), 1);
    assert!(client.send(&true));
    assert!(client.send(&false));
    let mut edges = Vec::new();
    wait_until(|| {
        server.poll();
        client.poll();
        edges.extend(server.drain::<bool>());
        edges.len() == 2
    });
    assert_eq!(
        edges,
        [
            Event::Input {
                slot: 0,
                value: true
            },
            Event::Input {
                slot: 0,
                value: false
            },
        ]
    );
}

#[test]
fn paused_consumer_keeps_the_last_input_when_the_backlog_is_full() {
    let mut server = Server::bind(loopback(), lobby(), String::new()).unwrap();
    let mut client = connect(&mut server, "Guest", "");
    assert_eq!(server.drain::<u32>().count(), 1);
    for i in 0..160u32 {
        assert!(client.send(&i));
        server.poll();
    }
    // A second join drives the listener while the first player's inputs remain queued.
    let other = connect(&mut server, "Other", "");
    assert_eq!(other.slot(), Some(1));
    let inputs: Vec<_> = server
        .drain::<u32>()
        .filter_map(|event| match event {
            Event::Input { slot: 0, value } => Some(value),
            _ => None,
        })
        .collect();
    assert!(inputs.len() <= 128);
    assert_eq!(inputs.last(), Some(&159));
}

#[test]
fn a_pending_snapshot_keeps_its_bytes_when_the_host_publishes_again() {
    use channel::{Encoder, SNAPSHOT, encode};
    let mut frames = Encoder::default();
    let waiting = frames.encode(SNAPSHOT, &"old world").unwrap();
    let current = frames.encode(SNAPSHOT, &"next").unwrap();
    assert_eq!(waiting, encode(SNAPSHOT, &"old world").unwrap());
    assert_eq!(current, encode(SNAPSHOT, &"next").unwrap());
    drop(current);
    assert!(
        frames
            .encode(SNAPSHOT, &"x".repeat(channel::MAX_SNAPSHOT))
            .is_err()
    );
    assert_eq!(
        frames.encode(SNAPSHOT, &42).unwrap(),
        encode(SNAPSHOT, &42).unwrap()
    );
    assert_eq!(waiting, encode(SNAPSHOT, &"old world").unwrap());
}

#[test]
fn split_headers_and_bodies_never_leak_bytes_from_the_last_snapshot() {
    use channel::{Channel, MAX_SNAPSHOT, SNAPSHOT, encode};
    let listener = std::net::TcpListener::bind(loopback()).unwrap();
    let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    sender.set_nodelay(true).unwrap();
    let mut receiver = Channel::new(listener.accept().unwrap().0).unwrap();
    let mut previous = Vec::new();
    for id in 1..=12 {
        let value = "x".repeat(20 - id);
        let frame = encode(SNAPSHOT, &value).unwrap();
        sender.write_all(&frame[..id]).unwrap();
        assert!(receiver.next(MAX_SNAPSHOT).unwrap().is_none());
        sender.write_all(&frame[id..]).unwrap();
        wait_until(|| {
            let Some((kind, body)) = receiver.next(MAX_SNAPSHOT).unwrap() else {
                return false;
            };
            assert_eq!(kind, SNAPSHOT);
            assert_eq!(serde_json::from_slice::<String>(body).unwrap(), value);
            std::mem::swap(&mut previous, body);
            true
        });
    }
}
