// SPDX-License-Identifier: MPL-2.0

//! Other programs that turn the antenna: our own ways to rotctld and PstRotator, and what else may come.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use perfect_sdr_rotor::{
    Connection, Limits, Order, Protocol, Rotor, Seen, Server, Setup, Speaks, Status,
};

const BOTH: Limits = Limits {
    left: 0.0,
    right: 450.0,
    elevation: Some((0.0, 180.0)),
};

fn at(azimuth: f64, elevation: f64) -> Seen {
    Seen {
        position: Some((azimuth, elevation)),
        moving: false,
    }
}

fn turn(azimuth: f64, elevation: Option<f64>) -> Order {
    Order::Turn { azimuth, elevation }
}

fn server(speaks: Speaks) -> Server {
    let server = Server::start(speaks, 0, false).unwrap();
    server.show(at(123.45, 6.0));
    server
}

#[track_caller]
fn until<T>(mut what: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = what() {
            return found;
        }
        assert!(Instant::now() < end, "this never happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
fn next_orders(server: &Server) -> Vec<Order> {
    until(|| Some(server.orders()).filter(|o| !o.is_empty()))
}

#[track_caller]
fn status(rotor: &Rotor, right: impl Fn(&Status) -> bool) -> Status {
    until(|| Some(rotor.status()).filter(|s| right(s)))
}

struct Client(TcpStream);

impl Client {
    fn new(server: &Server) -> Self {
        let stream = TcpStream::connect(server.address()).unwrap();
        let wait = Some(Duration::from_secs(10));
        stream.set_read_timeout(wait).unwrap();
        Self(stream)
    }

    fn say(&mut self, bytes: impl AsRef<[u8]>) {
        self.0.write_all(bytes.as_ref()).unwrap();
    }

    /// Compares what comes with what should come.
    #[track_caller]
    fn hears(&mut self, answer: &str) {
        let mut bytes = vec![0; answer.len()];
        self.0.read_exact(&mut bytes).unwrap();
        assert_eq!(String::from_utf8_lossy(&bytes), answer);
    }

    #[track_caller]
    fn asks(&mut self, question: &str, answer: &str) {
        self.say(format!("{question}\n"));
        self.hears(answer);
    }

    fn is_closed(&mut self) -> bool {
        match self.0.read(&mut [0; 64]) {
            Ok(count) => count == 0,
            Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        }
    }
}

/// Turns, stops and parks through a server, with our own way to such a program.
fn drive(server: &Server, protocol: Protocol) {
    let setup = Setup::new(protocol, server.address().to_string(), BOTH);
    let rotor = Rotor::connect(setup);
    let now = status(&rotor, |s| s.connection == Connection::Connected);
    let position = now.position.unwrap();
    assert!((position.azimuth - 123.45).abs() < 0.06, "{position:?}");
    assert_eq!(position.elevation, Some(6.0));

    rotor.turn(200.0, Some(45.0)).unwrap();
    assert_eq!(next_orders(server), [turn(200.0, Some(45.0))]);
    server.show(at(200.0, 45.0));
    status(&rotor, |s| {
        s.position
            .is_some_and(|p| p.azimuth == 200.0 && p.elevation == Some(45.0))
    });
    rotor.stop().unwrap();
    assert_eq!(next_orders(server), [Order::Stop]);
    rotor.park().unwrap();
    assert_eq!(next_orders(server).last(), Some(&Order::Park));
    assert_eq!(rotor.take_rejected(), None);
}

#[test]
fn our_own_way_to_rotctld_works() {
    let server = server(Speaks::Rotctld);
    drive(&server, Protocol::Rotctld);
    // Without a rotator the connection is given up, and tried again.
    let setup = Setup::new(Protocol::Rotctld, server.address().to_string(), BOTH);
    let rotor = Rotor::connect(setup);
    status(&rotor, |s| s.connection == Connection::Connected);
    server.show(Seen::default());
    status(&rotor, |s| matches!(s.connection, Connection::Retrying(_)));
}

/// A server whose answers have a free port to go to, and a socket on it.
fn messages(speaks: Speaks) -> (Server, UdpSocket) {
    until(|| {
        let server = Server::start(speaks, 0, false).ok()?;
        let back = UdpSocket::bind(("127.0.0.1", server.address().port() + 1)).ok()?;
        back.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        server.show(at(123.45, 6.0));
        Some((server, back))
    })
}

#[test]
fn our_own_way_to_pst_rotator_works() {
    let (server, back) = messages(Speaks::PstRotator);
    drop(back);
    drive(&server, Protocol::PstRotator);
}

#[test]
fn answers_as_rotctld_does() {
    let server = server(Speaks::Rotctld);
    let mut client = Client::new(&server);
    client.asks("p", "123.45\n6.00\n");
    client.asks("\\get_pos\r", "123.45\n6.00\n");
    client.asks("p p", "123.45\n6.00\n123.45\n6.00\n");
    client.asks(
        "+\\get_pos",
        "get_pos:\nAzimuth: 123.45\nElevation: 6.00\nRPRT 0\n",
    );
    client.asks(";p", "get_pos:;Azimuth: 123.45;Elevation: 6.00;RPRT 0\n");
    client.asks("|p", "get_pos:|Azimuth: 123.45|Elevation: 6.00|RPRT 0\n");
    client.asks("_", "Perfect SDR\n");
    client.asks("+_", "get_info:\nInfo: Perfect SDR\nRPRT 0\n");
    client.asks("s", "\n");
    client.asks("C az 5", "RPRT -1\n");
    client.asks("R 1", "RPRT -11\n");
    client.asks("w AZ 1 2 3", "RPRT -11\n");
    client.asks("+\\dance 1", "dance: 1\nRPRT -11\n");
    // A comment and an empty line have no answer.
    client.asks("# hello\n\nS", "RPRT 0\n");
    assert_eq!(server.orders(), [Order::Stop]);

    client.asks("+P 90 45", "set_pos: 90 45\nRPRT 0\n");
    assert_eq!(server.orders(), [turn(90.0, Some(45.0))]);
    client.asks("\\set_pos -90,5 0", "RPRT 0\n");
    assert_eq!(server.orders(), [turn(269.5, Some(0.0))]);
    client.asks("\\stop", "RPRT 0\n");
    client.asks("K", "RPRT 0\n");
    assert_eq!(server.orders(), [Order::Stop, Order::Park]);
    client.asks("M 16 50", "RPRT 0\n");
    assert_eq!(server.orders(), [turn(133.45, None)]);
    client.asks("M 4 -1", "RPRT 0\n");
    assert_eq!(server.orders(), [turn(123.45, Some(0.0))]);
    client.asks("M 3 50", "RPRT -1\n");
    client.asks("M 2 101", "RPRT -1\n");

    client.asks(
        "\\dump_state",
        "1\n2\nmin_az=-180.000000\nmax_az=450.000000\nmin_el=-90.000000\nmax_el=180.000000\n\
         south_zero=0\nrot_type=AzEl\ndone\n",
    );
    client.asks("1", "Model name: Perfect SDR\n");
    client.say("q\n");
    until(|| client.is_closed().then_some(()));
}

#[test]
fn only_directions_become_orders() {
    let server = server(Speaks::Rotctld);
    let mut client = Client::new(&server);
    for wrong in [
        "P",
        "P 1",
        "P a b",
        "P nan 0",
        "P inf 0",
        "P 1e999 0",
        "P 451 0",
        "P 0 181",
        "P 0 nan",
    ] {
        client.asks(wrong, "RPRT -1\n");
    }
    server.show(Seen::default());
    for command in ["p", "P 1 1", "K", "M 8 1"] {
        client.asks(command, "RPRT -6\n");
    }
    assert_eq!(server.orders(), []);
    // A stop is always taken.
    client.asks("S", "RPRT 0\n");
    assert_eq!(server.orders(), [Order::Stop]);
}

#[test]
fn survives_whatever_comes() {
    let server = server(Speaks::Rotctld);
    let mut client = Client::new(&server);
    // Far too long, and with a command in it that does not count.
    client.say(vec![b'P'; 100_000]);
    client.asks(" 10 10", "RPRT -1\n");
    client.asks("p", "123.45\n6.00\n");
    // Bytes without sense, always the same ones.
    let mut seed = 1u32;
    for _ in 0..50 {
        let mut noise = Client::new(&server);
        let bytes: Vec<u8> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .take(500)
        .collect();
        // It may hang up in the middle.
        let _ = noise.0.write_all(&bytes);
        client.asks("p", "123.45\n6.00\n");
    }
    server.orders();
    // A web page that tries it through the browser.
    let mut page = Client::new(&server);
    let _ = page
        .0
        .write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\nP 10 10\n");
    until(|| page.is_closed().then_some(()));
    assert_eq!(server.orders(), []);
}

#[test]
fn many_programs_at_once() {
    let server = server(Speaks::Rotctld);
    let mut first = Client::new(&server);
    let mut clients: Vec<Client> = (0..8).map(|_| Client::new(&server)).collect();
    // Half a line of one does not hold the others.
    first.say("P 10");
    for client in &mut clients {
        client.asks("p", "123.45\n6.00\n");
    }
    first.asks("0 20", "RPRT 0\n");
    assert_eq!(server.orders(), [turn(100.0, Some(20.0))]);
    // Those that say nothing make room for new ones.
    let _silent: Vec<Client> = (0..40).map(|_| Client::new(&server)).collect();
    Client::new(&server).asks("p", "123.45\n6.00\n");
}

#[test]
fn the_port_is_free_afterwards() {
    for speaks in Speaks::ALL {
        let server = until(|| Server::start(speaks, 0, false).ok());
        let address = server.address();
        assert!(address.ip().is_loopback());
        let mut client = (speaks == Speaks::Rotctld).then(|| Client::new(&server));
        if let Some(client) = &mut client {
            client.asks("S", "RPRT 0\n");
        }
        let taken = Server::start(speaks, address.port(), false).err().unwrap();
        assert!(taken.contains("used by another program"), "{taken}");
        let start = Instant::now();
        drop(server);
        assert!(start.elapsed() < Duration::from_secs(1));
        Server::start(speaks, address.port(), false).unwrap();
        if let Some(client) = &mut client {
            assert!(client.is_closed());
        }
    }
    let open = Server::start(Speaks::Rotctld, 0, true).unwrap();
    assert!(open.address().ip().is_unspecified());
}

fn tell(server: &Server, text: impl AsRef<[u8]>) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.send_to(text.as_ref(), server.address()).unwrap();
    socket.local_addr().unwrap()
}

#[track_caller]
fn hears(back: &UdpSocket) -> String {
    let mut bytes = [0; 100];
    let count = back.recv(&mut bytes).unwrap();
    String::from_utf8_lossy(&bytes[..count]).into()
}

#[test]
fn understands_the_messages_of_pst_rotator() {
    let (server, back) = messages(Speaks::PstRotator);
    tell(&server, "<PST>AZ?</PST>");
    assert_eq!(hears(&back), "AZ:123.5\r");
    tell(&server, "<PST>EL?</PST>");
    assert_eq!(hears(&back), "EL:6\r");
    tell(&server, "<PST>TGA?</PST>");
    assert_eq!(hears(&back), "TGA:123.5\r");
    assert_eq!(server.orders(), []);

    tell(&server, "<PST><AZIMUTH>85</AZIMUTH></PST>");
    assert_eq!(next_orders(&server), [turn(85.0, None)]);
    tell(&server, "<PST>TGA?</PST>");
    assert_eq!(hears(&back), "TGA:85\r");
    tell(&server, "<PST><ELEVATION>20.5</ELEVATION></PST>\r\n");
    assert_eq!(next_orders(&server), [turn(85.0, Some(20.5))]);
    tell(
        &server,
        "<PST><STOP>1</STOP><TRACK>0</TRACK><AZIMUTH>90</AZIMUTH><ELEVATION>10</ELEVATION></PST>",
    );
    assert_eq!(next_orders(&server), [Order::Stop, turn(90.0, Some(10.0))]);
    tell(&server, "<PST><PARK>1</PARK></PST>");
    assert_eq!(next_orders(&server), [Order::Stop, Order::Park]);
    // Without a rotator there is no answer, but the next one is.
    server.show(Seen::default());
    tell(&server, "<PST>AZ?</PST>");
    std::thread::sleep(Duration::from_millis(100));
    server.show(at(1.0, 2.0));
    tell(&server, "<PST>EL?</PST>");
    assert_eq!(hears(&back), "EL:2\r");
}

#[test]
fn understands_the_messages_of_n1mm() {
    let (server, _back) = messages(Speaks::N1mm);
    tell(
        &server,
        "<N1MMRotor>\r\n\t<rotor>beam</rotor>\r\n\t<goazi>55.0</goazi>\r\n\t<offset>0.0</offset>\r\n\t\
         <bidirectional>0</bidirectional>\r\n\t<freqband>14</freqband>\r\n</N1MMRotor>",
    );
    assert_eq!(next_orders(&server), [turn(55.0, None)]);
    // The antenna is mounted across, so the rotator has to be elsewhere.
    tell(
        &server,
        "<N1MMRotor><rotor>1</rotor><goazi>55.0</goazi><offset>90</offset></N1MMRotor>",
    );
    assert_eq!(next_orders(&server), [turn(325.0, None)]);
    tell(
        &server,
        "<N1MMRotor><stop><rotor>beam</rotor><freqband>21.0</freqband></stop></N1MMRotor>",
    );
    assert_eq!(next_orders(&server), [Order::Stop]);
}

#[test]
fn takes_no_broken_message_for_an_order() {
    let (server, back) = messages(Speaks::PstRotator);
    for wrong in [
        "",
        "AZ?",
        "<PST>",
        "<PST></PST>",
        "<PST>?</PST>",
        "<PST>AZ",
        "<PST>ü?<ü></PST>",
        "<PST><AZIMUTH>85</PST>",
        "<PST><AZIMUTH>nan</AZIMUTH></PST>",
        "<PST><AZIMUTH>1e9</AZIMUTH></PST>",
        "<PST><AZIMUTH></AZIMUTH><ELEVATION>10</ELEVATION></PST>",
        "<PST><AZIMUTH>85</AZIMUTH><ELEVATION>x</ELEVATION></PST>",
        "<PST><STOP>0</STOP></PST>",
        "</PST><PST>",
        "<N1MMRotor><goazi>north</goazi></N1MMRotor>",
        "<N1MMRotor><goazi>500</goazi></N1MMRotor>",
        "<N1MMRotor><goazi>5</goazi><offset>nan</offset></N1MMRotor>",
        "<N1MMRotor></N1MMRotor>",
    ] {
        tell(&server, wrong);
    }
    tell(&server, [0xff; 5000]);
    tell(&server, "<PST>EL?</PST>");
    assert_eq!(hears(&back), "EL:6\r");
    assert_eq!(server.orders(), []);
}
