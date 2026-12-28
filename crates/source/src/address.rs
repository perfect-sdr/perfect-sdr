// SPDX-License-Identifier: MPL-2.0

//! Addresses of radios on the network.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::Duration;

use dns_lookup::{AddrInfoHints, getaddrinfo};

use crate::{
    devices, file, hermes, iq, kiwi, pluto, rtl_tcp, shift, sound_card, spyserver, station, tci,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);

/// What is wrong with the address of a WebSDR or OpenWebRX. They send sound to a browser and no raw signal. A KiwiSDR has
/// an address of its own, see [`scheme`].
pub const WEB_PAGE: &str =
    "this is a web page and opens in a browser, not a radio that sends its signal to programs";

/// How the addresses of the kinds of radios on the network begin, except for `rtl_tcp`, and their usual ports.
const SCHEMES: [(&str, u16); 5] = [
    (spyserver::SCHEME, spyserver::DEFAULT_PORT),
    (kiwi::SCHEME, kiwi::DEFAULT_PORT),
    (hermes::SCHEME, hermes::DEFAULT_PORT),
    (tci::SCHEME, tci::DEFAULT_PORT),
    (station::SCHEME, station::DEFAULT_PORT),
];

/// The beginning of an address that tells the kind of radio, and what follows it: `sdr://` for a SpyServer, `kiwi://` for
/// a KiwiSDR, `hl2://` for a Hermes Lite 2, `tci://` for the TCI protocol and `station://` for a remote station. `None` is another address, such as that of
/// an `rtl_tcp` server.
pub fn scheme(address: &str) -> Option<(&'static str, &str)> {
    if let Some(rest) = spyserver::without_scheme(address) {
        return Some((spyserver::SCHEME, rest));
    }
    let address = address.trim();
    SCHEMES.into_iter().find_map(|(scheme, _)| {
        let start = address.get(..scheme.len())?;
        let rest = &address[scheme.len()..];
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| (scheme, rest.strip_suffix('/').unwrap_or(rest)))
    })
}

/// Whether radios of this kind usually belong to somebody else, who shares them over the internet.
pub fn belongs_to_others(address: &str) -> bool {
    matches!(scheme(address), Some((spyserver::SCHEME | kiwi::SCHEME, _)))
}

/// The address with its port, written the same way for everybody who means the same server: `Radio.local` and
/// `rtl_tcp://radio.local:1234` are both `radio.local:1234`, and a SpyServer is `sdr://radio.local:5555`. Other texts,
/// such as sticks on USB, stay as they are.
pub fn full_address(address: &str) -> String {
    let address = address.trim();
    if devices::is_address(address) || file::is_address(address) || sound_card::is_address(address)
    {
        return address.into();
    }
    if iq::is_address(address) {
        return address.into();
    }
    if let Some((hz, radio)) = shift::parts(address) {
        return shift::address(hz, &full_address(radio));
    }
    if let Some(rest) = pluto::without_scheme(address) {
        return match pluto::parts(rest) {
            Ok((host, port, sockets)) => {
                let host = match host.contains(':') {
                    true => format!("[{host}]"),
                    false => host,
                };
                let (scheme, wishes) = (pluto::SCHEME, pluto::wishes(sockets));
                format!("{scheme}{}:{port}{wishes}", host.to_ascii_lowercase())
            }
            Err(_) => address.into(),
        };
    }
    let (home, radio) = station::divide(address);
    if station::is_address(home) && !radio.is_empty() {
        return station::with_radio(&full_address(home), &station::radio_name(radio));
    }
    let (scheme, found) = match scheme(address) {
        Some((scheme, rest)) => {
            let port = SCHEMES.iter().find(|s| s.0 == scheme).map_or(0, |s| s.1);
            (scheme, split(rest, port))
        }
        None => (
            "",
            split(rtl_tcp::without_scheme(address), rtl_tcp::DEFAULT_PORT),
        ),
    };
    match found {
        Ok((host, port)) if host.contains(':') => {
            format!("{scheme}[{}]:{port}", host.to_ascii_lowercase())
        }
        Ok((host, port)) => format!("{scheme}{}:{port}", host.to_ascii_lowercase()),
        Err(_) => address.into(),
    }
}

/// Host and port of `host`, `host:port` or `[ipv6]:port`.
pub(crate) fn split(address: &str, usual_port: u16) -> io::Result<(String, u16)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid address \"{address}\""),
        )
    };
    let address = address.trim();
    if ["http://", "https://"]
        .iter()
        .any(|s| address.starts_with(s))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, WEB_PAGE));
    }
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        let (host, rest) = rest.split_once(']').ok_or_else(invalid)?;
        (host, rest.strip_prefix(':'))
    } else if address.parse::<IpAddr>().is_ok() {
        (address, None)
    } else {
        match address.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (address, None),
        }
    };
    let port = match port {
        Some(port) => port.parse().map_err(|_| invalid())?,
        None => usual_port,
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(invalid());
    }
    Ok((host.to_string(), port))
}

/// All addresses of the host, IPv4 first.
///
/// `rtl_tcp` usually listens on IPv4 only, while resolvers often return just the IPv6 address of a `.local` name.
/// Asking for the IPv4 addresses separately is what makes such names work.
pub(crate) fn addresses(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let mut addresses: Vec<SocketAddr> = Vec::new();
    let mut lookup_error = None;
    for family in [dns_lookup::AddrFamily::Inet, dns_lookup::AddrFamily::Inet6] {
        let hints = AddrInfoHints {
            address: family.into(),
            socktype: dns_lookup::SockType::Stream.into(),
            ..Default::default()
        };
        match getaddrinfo(Some(host), Some(&port.to_string()), Some(hints)) {
            Ok(found) => addresses.extend(found.flatten().map(|a| a.sockaddr)),
            Err(e) => lookup_error = Some(io::Error::from(e)),
        }
    }
    addresses.dedup();
    match addresses.is_empty() {
        true => Err(lookup_error
            .unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "host not found"))),
        false => Ok(addresses),
    }
}

/// Tries every address of the host.
pub(crate) fn open(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut error = io::Error::new(io::ErrorKind::NotFound, "host not found");
    // If nothing answers, report the first address: the IPv4 one is where the server most likely is.
    let mut first = true;
    for address in addresses(host, port)? {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(e) if first => {
                error = io::Error::new(e.kind(), format!("{address}: {e}"));
                first = false;
            }
            Err(_) => {}
        }
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_server_has_one_full_address() {
        for address in ["radio.local", " Radio.local:1234 ", "rtl_tcp://radio.local"] {
            assert_eq!(full_address(address), "radio.local:1234");
        }
        assert_eq!(full_address("radio.local:1235"), "radio.local:1235");
        assert_eq!(full_address("fe80::1"), "[fe80::1]:1234");
        for address in [
            "sdr://Radio.local",
            "SDR://radio.local:5555/",
            "spyserver://radio.local",
        ] {
            assert_eq!(full_address(address), "sdr://radio.local:5555");
        }
        assert_eq!(full_address("sdr://fe80::1"), "sdr://[fe80::1]:5555");
        for address in [
            "pluto://",
            "Pluto://192.168.2.1/",
            "pluto://192.168.2.1:30431?rx=1",
        ] {
            assert_eq!(full_address(address), "pluto://192.168.2.1:30431");
        }
        assert_eq!(
            full_address("pluto://Radio.local?tx=2"),
            "pluto://radio.local:30431?rx=1&tx=2"
        );
        assert_eq!(full_address("KIWI://Kiwi.local/"), "kiwi://kiwi.local:8073");
        assert_eq!(full_address("hl2://10.0.0.7"), "hl2://10.0.0.7:1024");
        assert_eq!(full_address("tci://pc:40001"), "tci://pc:40001");
        for address in ["station://Shack.local", " STATION://shack.local:7388/"] {
            assert_eq!(full_address(address), "station://shack.local:7388");
            let second = format!("{address}?radio=usb:0001");
            let whole = "station://shack.local:7388?radio=usb-0001";
            assert_eq!(full_address(&second), whole);
            assert_eq!(full_address(whole), whole);
            assert_eq!(
                station::divide(whole),
                ("station://shack.local:7388", "usb-0001")
            );
            assert_eq!(station::parts(whole).unwrap(), ("shack.local".into(), 7388));
        }
        for same in [
            "pluto://radio.local?rx=3",
            "http://radio.local:8901/",
            "sdr://",
            "[fe80::1]:1234",
            "usb:00000001",
            "",
            "host:",
        ] {
            assert_eq!(full_address(same), same);
        }
    }

    #[test]
    fn knows_the_kinds_of_radios() {
        assert_eq!(scheme(" tci://a:1/ "), Some(("tci://", "a:1")));
        assert_eq!(scheme("spyserver://a"), Some(("sdr://", "a")));
        for other in ["kiwi:1234", "rtl_tcp://a", "http://a", "usb:hackrf", ""] {
            assert_eq!(scheme(other), None, "{other}");
        }
        assert!(belongs_to_others("kiwi://a") && belongs_to_others("sdr://a"));
        assert!(!belongs_to_others("hl2://a") && !belongs_to_others("a:1234"));
    }

    #[test]
    fn splits_addresses() {
        let ok = |a: &str| split(rtl_tcp::without_scheme(a), 1234).unwrap();
        assert_eq!(ok("radio.local"), ("radio.local".into(), 1234));
        assert_eq!(ok(" radio.local:4000 "), ("radio.local".into(), 4000));
        assert_eq!(ok("rtl_tcp://10.0.0.2:1"), ("10.0.0.2".into(), 1));
        assert_eq!(ok("[::1]:99"), ("::1".into(), 99));
        assert_eq!(ok("fe80::1"), ("fe80::1".into(), 1234));
        for bad in ["", "host:", "host:99999", ":1234", "a b"] {
            assert!(split(bad, 1234).is_err(), "{bad}");
        }
    }

    #[test]
    fn says_that_a_web_page_is_no_radio() {
        let error = split("http://radio.local:8901/", 1234).unwrap_err();
        assert_eq!(error.to_string(), WEB_PAGE);
    }
}
