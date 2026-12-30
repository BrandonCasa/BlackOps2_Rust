use super::*;
use crate::multiplayer::network::{
    Server,
    tests::{lobby, loopback, wait_until},
};

fn probe(browser: &mut Browser, server: &mut Server) {
    let addr = server.local_addr().unwrap();
    browser.socket.send_to(&browser.request, addr).unwrap();
    wait_until(|| {
        server.poll();
        browser.poll() && !browser.listings().is_empty()
    });
}

#[test]
fn public_listener_replies_to_loopback_lookup_and_updates_population() {
    let mut game = lobby();
    game.public = true;
    let mut server = Server::bind(loopback(), game.clone(), String::new()).unwrap();
    server.reserve_host();
    let addr = server.local_addr().unwrap();
    let mut browser = Browser::new(addr.port()).unwrap();
    probe(&mut browser, &mut server);
    assert_eq!(browser.listings().len(), 1);
    let found = browser.find(false, Some("tdm")).unwrap();
    assert_eq!(found.addr, addr);
    assert_eq!(found.lobby, game);
    assert_eq!(found.players, 1);
    assert!(browser.find(true, None).is_none());
    assert!(browser.find(false, Some("dom")).is_none());
}

#[test]
fn password_protected_matches_are_visible_but_require_explicit_join() {
    let mut game = lobby();
    game.public = true;
    let mut server = Server::bind(loopback(), game, "friends".into()).unwrap();
    let mut browser = Browser::new(server.local_addr().unwrap().port()).unwrap();
    probe(&mut browser, &mut server);
    assert!(browser.listings()[0].locked);
    assert!(browser.find(false, None).is_none());
}

#[test]
fn private_servers_do_not_open_a_discovery_socket() {
    let mut public = lobby();
    public.public = true;
    let server = Server::bind(loopback(), public.clone(), String::new()).unwrap();
    let addr = server.local_addr().unwrap();
    drop(server);

    // Occupy the UDP endpoint. A private host still has the TCP port to itself.
    let _occupied = UdpSocket::bind(addr).unwrap();
    let private = Server::bind(addr, lobby(), String::new()).unwrap();
    assert_eq!(private.local_addr().unwrap(), addr);
    drop(private);
    assert!(Server::bind(addr, public.clone(), String::new()).is_err());

    // An automatically allocated TCP port may be reassigned in this situation.
    let mut candidate = TcpListener::bind(addr).unwrap();
    let discovery = Discovery::bind(loopback(), &mut candidate, &public, false).unwrap();
    let chosen = candidate.local_addr().unwrap();
    assert_ne!(chosen, addr);
    assert_eq!(chosen, discovery.socket.local_addr().unwrap());
}

#[test]
fn automatic_discovery_retries_a_udp_candidate_already_taken_on_tcp() {
    let (occupied, first) = shared_port(|| UdpSocket::bind(loopback())).unwrap();
    let mut first = Some(first);
    let (tcp, udp) = shared_port(|| match first.take() {
        Some(socket) => Ok(socket),
        None => UdpSocket::bind(loopback()),
    })
    .unwrap();
    assert_ne!(occupied.local_addr().unwrap(), tcp.local_addr().unwrap());
    assert_eq!(tcp.local_addr().unwrap(), udp.local_addr().unwrap());
}

#[test]
fn duplicate_interfaces_collapse_and_full_games_are_excluded() {
    let mut browser = Browser::new(49760).unwrap();
    let advert = |players| Advert {
        id: 42,
        lobby: Lobby {
            public: true,
            ..lobby()
        },
        players,
        locked: false,
    };
    let addr = (Ipv4Addr::LOCALHOST, 49760).into();
    assert!(browser.record(addr, advert(4), browser.sent));
    assert!(!browser.record(addr, advert(4), browser.sent));
    assert!(!browser.record(
        (Ipv4Addr::new(192, 168, 1, 2), 49760).into(),
        advert(4),
        browser.sent,
    ));
    assert_eq!(browser.listings().len(), 1);
    assert_eq!(browser.listings()[0].addr, addr);
    assert!(browser.find(false, None).is_none());
    assert!(browser.record(addr, advert(1), browser.sent));
    assert_eq!(browser.find(false, None).unwrap().players, 1);

    browser.sent -= REFRESH;
    browser.listings[0].seen -= EXPIRY;
    assert!(browser.poll());
    assert!(browser.listings().is_empty());
}
