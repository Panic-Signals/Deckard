//! Talking to Native Instruments' licensing service (NTKDaemon): protobuf messages over a
//! ZeroMQ request socket (ZMTP 3.0, no encryption, this machine only). Only what DECKARD
//! asks is here, so neither library is needed.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// The version of its messages this speaks (the service refuses any other by name).
const VERSION: u64 = 17;
/// Longest answer taken (its product list is some 16 kB).
const MAX: u64 = 16 << 20;

/// What's asked, by its field in the service's message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Ask {
    LoggedIn = 9,
    Activate = 26,
    Logout = 57,
    DeviceCode = 58,
    CheckForAccess = 60,
    UserInfo = 64,
    KnownProducts = 69,
}

const ERROR: u32 = 2;
const HEADER: u32 = 1;

/// A protobuf field's value.
pub(crate) enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

impl Value<'_> {
    pub(crate) fn int(&self) -> u64 {
        if let Value::Int(n) = self { *n } else { 0 }
    }

    pub(crate) fn text(&self) -> String {
        if let Value::Bytes(b) = self { String::from_utf8_lossy(b).into_owned() } else { String::new() }
    }
}

fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..64).step_by(7) {
        let (first, rest) = b.split_first()?;
        *b = rest;
        n |= u64::from(first & 127) << shift;
        if first & 128 == 0 {
            return Some(n);
        }
    }
    None
}

/// A message's fields, up to anything that can't be read.
pub(crate) fn fields(mut b: &[u8]) -> Vec<(u32, Value<'_>)> {
    let mut out = Vec::new();
    while let Some(tag) = varint(&mut b) {
        let fixed = match tag & 7 {
            0 => {
                let Some(n) = varint(&mut b) else { break };
                out.push(((tag >> 3) as u32, Value::Int(n)));
                continue;
            }
            1 => 8,
            5 => 4,
            2 => {
                let Some(n) = varint(&mut b) else { break };
                usize::try_from(n).unwrap_or(usize::MAX)
            }
            _ => break,
        };
        let Some((part, rest)) = b.split_at_checked(fixed) else { break };
        b = rest;
        if tag & 7 == 2 {
            out.push(((tag >> 3) as u32, Value::Bytes(part)));
        }
    }
    out
}

fn put_varint(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

pub(crate) fn put_int(out: &mut Vec<u8>, field: u32, n: u64) {
    put_varint(out, u64::from(field) << 3);
    put_varint(out, n);
}

pub(crate) fn put_bytes(out: &mut Vec<u8>, field: u32, b: &[u8]) {
    put_varint(out, u64::from(field) << 3 | 2);
    put_varint(out, b.len() as u64);
    out.extend(b);
}

/// A whole message: its header, and `body` as field `what`.
pub(crate) fn message(what: u32, body: &[u8]) -> Vec<u8> {
    let (mut version, mut header, mut out) = (Vec::new(), Vec::new(), Vec::new());
    put_int(&mut version, 3, VERSION);
    put_bytes(&mut header, 1, &version);
    put_bytes(&mut out, HEADER, &header);
    put_bytes(&mut out, what, body);
    out
}

/// ZMTP's greeting: version 3.0, no security.
pub(crate) fn greeting() -> [u8; 64] {
    let mut g = [0u8; 64];
    (g[0], g[9], g[10]) = (0xff, 0x7f, 3);
    g[12..16].copy_from_slice(b"NULL");
    g
}

/// ZMTP's READY command, for a socket of `kind` ("REQ").
pub(crate) fn ready(kind: &str) -> Vec<u8> {
    let mut body = b"\x05READY\x0bSocket-Type".to_vec();
    body.extend((kind.len() as u32).to_be_bytes());
    body.extend(kind.as_bytes());
    [&[4, body.len() as u8], &body[..]].concat()
}

const MORE: u8 = 1;
const LONG: u8 = 2;
const COMMAND: u8 = 4;

/// Send `payload` as a request (or its answer) has it: after an empty frame.
pub(crate) fn send(s: &mut impl Write, payload: &[u8]) -> std::io::Result<()> {
    let mut out = vec![MORE, 0, LONG];
    out.extend((payload.len() as u64).to_be_bytes());
    out.extend(payload);
    s.write_all(&out)
}

/// The next message's last frame (commands passed over).
pub(crate) fn receive(s: &mut impl Read) -> std::io::Result<Vec<u8>> {
    loop {
        let mut flags = [0u8];
        s.read_exact(&mut flags)?;
        let len = if flags[0] & LONG != 0 {
            let mut n = [0u8; 8];
            s.read_exact(&mut n)?;
            u64::from_be_bytes(n)
        } else {
            let mut n = [0u8];
            s.read_exact(&mut n)?;
            u64::from(n[0])
        };
        if len > MAX {
            return Err(std::io::Error::other("an answer too long"));
        }
        let mut body = vec![0; len as usize];
        s.read_exact(&mut body)?;
        if flags[0] & (MORE | COMMAND) == 0 {
            return Ok(body);
        }
    }
}

/// Whether the service answers at `at` yet.
pub(crate) fn answers(at: SocketAddr) -> bool {
    TcpStream::connect_timeout(&at, Duration::from_secs(1)).is_ok()
}

/// Ask the service at `at`, and the answer's body (its field in the message doesn't
/// matter: each question has one kind of answer). What it refused is the error.
pub(crate) fn ask(at: SocketAddr, what: Ask, body: &[u8], wait: Duration) -> Result<Vec<u8>, String> {
    let talk = || -> std::io::Result<Vec<u8>> {
        let mut s = TcpStream::connect_timeout(&at, Duration::from_secs(5))?;
        s.set_read_timeout(Some(wait))?;
        s.set_write_timeout(Some(Duration::from_secs(5)))?;
        s.write_all(&greeting())?;
        s.read_exact(&mut [0u8; 64])?;
        s.write_all(&ready("REQ"))?;
        send(&mut s, &message(what as u32, body))?;
        receive(&mut s)
    };
    let answer = talk().map_err(|e| format!("Native Instruments' service: {e}"))?;
    for (n, v) in fields(&answer) {
        match (n, v) {
            (HEADER, _) => {}
            (ERROR, Value::Bytes(b)) => {
                let says = fields(b).iter().find(|(n, _)| *n == 2).map(|(_, v)| v.text()).unwrap_or_default();
                return Err(if says.is_empty() { "Native Instruments' service refused".into() } else { says });
            }
            (_, Value::Bytes(b)) => return Ok(b.to_vec()),
            _ => {}
        }
    }
    Err("Native Instruments' service gave no answer".into())
}
