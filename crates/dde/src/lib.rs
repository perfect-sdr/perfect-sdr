// SPDX-License-Identifier: MPL-2.0

//! A server for Dynamic Data Exchange, the way in which Windows programs of the nineties hand each other texts.
//!
//! A program asks for a service, a topic and an item, and gets the text of it once or again whenever it changes. There is
//! only one kind of data here: text in the code page of Windows that ends with a zero.

#[cfg(windows)]
mod windows;

/// A service, one of its topics, and the items in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub service: &'static str,
    pub topic: &'static str,
    pub items: &'static [&'static str],
}

/// Answers until it is dropped.
pub struct Server {
    #[cfg(windows)]
    inner: windows::Inner,
}

impl Server {
    /// Whether this system has DDE at all.
    pub const EXISTS: bool = cfg!(windows);

    #[cfg(windows)]
    pub fn start(offers: &'static [Offer]) -> Result<Self, String> {
        Ok(Self {
            inner: windows::Inner::start(offers)?,
        })
    }

    #[cfg(not(windows))]
    pub fn start(_: &'static [Offer]) -> Result<Self, String> {
        Err("Only Windows has DDE".into())
    }

    /// Gives an item another text, which goes to all programs that wait for it.
    pub fn set(&self, item: &'static str, text: &str) {
        #[cfg(windows)]
        self.inner.set(item, text);
        #[cfg(not(windows))]
        let _ = (item, text);
    }

    /// How many conversations there are.
    pub fn clients(&self) -> usize {
        #[cfg(windows)]
        return self.inner.clients();
        #[cfg(not(windows))]
        0
    }
}

/// The text as DDE wants it: one byte for each letter, and a zero at the end. What does not fit becomes a question mark.
pub fn bytes(text: &str) -> Vec<u8> {
    let one = |c: char| match c {
        '\0' => b' ',
        c if c.is_ascii() => c as u8,
        _ => b'?',
    };
    text.chars().map(one).chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_ends_with_a_zero() {
        assert_eq!(bytes("AZ:1.5"), b"AZ:1.5\0");
        assert_eq!(bytes("\u{fc}\0a"), b"? a\0");
    }

    #[cfg(not(windows))]
    #[test]
    fn says_that_there_is_none() {
        let offer: &[Offer] = &[];
        assert_eq!(Server::EXISTS, cfg!(windows));
        assert!(Server::start(offer).is_err());
    }

    /// Asks the server like an old program would.
    #[cfg(windows)]
    #[test]
    fn answers_a_client() {
        const OFFERS: &[Offer] = &[Offer {
            service: "PerfectSdrTest",
            topic: "Topic",
            items: &["Item"],
        }];
        let server = Server::start(OFFERS).unwrap();
        server.set("Item", "SNISS AZ1.0");
        let ask = |item| windows::ask("PerfectSdrTest", "Topic", item);
        assert_eq!(ask("Item"), Some("SNISS AZ1.0".into()));
        assert_eq!(ask("Other"), None);
    }
}
