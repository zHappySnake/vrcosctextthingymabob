//! Minimal OSC 1.0 message encoder + UDP sender. Only what VRChat's chatbox needs.

use std::net::{ToSocketAddrs, UdpSocket};

pub enum Arg<'a> {
    Str(&'a str),
    Bool(bool),
}

fn push_padded_str(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(s.as_bytes());
    // OSC strings are null-terminated and padded to a multiple of 4 bytes.
    let pad = 4 - (s.len() % 4);
    buf.extend(std::iter::repeat_n(0u8, pad));
}

pub fn encode(addr: &str, args: &[Arg]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(64);
    push_padded_str(&mut buf, addr);

    let mut tags = String::from(",");
    for a in args {
        tags.push(match a {
            Arg::Str(_) => 's',
            Arg::Bool(true) => 'T',
            Arg::Bool(false) => 'F',
        });
    }
    push_padded_str(&mut buf, &tags);

    for a in args {
        if let Arg::Str(s) = a {
            push_padded_str(&mut buf, s);
        }
        // T/F carry no payload bytes.
    }
    buf
}

pub struct Sender {
    socket: UdpSocket,
}

impl Sender {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self { socket: UdpSocket::bind("0.0.0.0:0")? })
    }

    pub fn send(&self, target: &str, addr: &str, args: &[Arg]) -> std::io::Result<()> {
        let dest = target
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| std::io::Error::other("could not resolve target"))?;
        self.socket.send_to(&encode(addr, args), dest)?;
        Ok(())
    }

    /// `/chatbox/input s b n` — text, send immediately (skip keyboard), play notification sound.
    pub fn chatbox(&self, target: &str, text: &str, notify: bool) -> std::io::Result<()> {
        self.send(target, "/chatbox/input", &[Arg::Str(text), Arg::Bool(true), Arg::Bool(notify)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_chatbox_message() {
        let msg = encode("/chatbox/input", &[Arg::Str("hi"), Arg::Bool(true), Arg::Bool(false)]);
        let mut expected = Vec::new();
        expected.extend_from_slice(b"/chatbox/input\0\0"); // 14 chars -> 16
        expected.extend_from_slice(b",sTF\0\0\0\0"); // 4 chars -> 8
        expected.extend_from_slice(b"hi\0\0"); // 2 chars -> 4
        assert_eq!(msg, expected);
    }

    #[test]
    fn pads_exact_multiple_of_four() {
        let msg = encode("/abc", &[]);
        assert_eq!(&msg[..8], b"/abc\0\0\0\0");
    }
}
