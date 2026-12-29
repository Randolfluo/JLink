//! A single local supplicant. Only accept a unicast exchange directed to our
//! selected interface and bind the conversation to its first authenticator.
use super::Failure;
use crate::{accounts::Secret, network::Link};
use std::net::Ipv4Addr;
use windows_sys::Win32::Security::Cryptography::{BCRYPT_MD5_ALG_HANDLE, BCryptHash};
use zeroize::Zeroizing;

const GROUP: [u8; 6] = [1, 0xd0, 0xf8, 0, 0, 3];
const JNU_SUCCESS_LEN: usize = 257;
pub type Frame = Zeroizing<Vec<u8>>;
pub enum Action {
    Ignore,
    Identity(Frame),
    Challenge(Frame),
    Accepted,
}
#[derive(PartialEq)]
enum Phase {
    Start,
    Identity,
    Response(u8),
    Online,
}

pub struct Exchange {
    local: [u8; 6],
    peer: Option<[u8; 6]>,
    name: String,
    secret: Option<Secret>,
    params: [u8; 23],
    phase: Phase,
    replies: u8,
}

// Only emit fields we can populate from our own client and local link.
// Unknown vendor fields, third-party client signatures and version claims
// are deliberately absent. Lengths include each TLV's type and size octets.
fn extension(mac: [u8; 6]) -> [u8; 96] {
    const VENDOR: [u8; 4] = 0x1311u32.to_be_bytes();
    let mut out = [0u8; 96];
    out[23..27].copy_from_slice(&VENDOR);
    out[27..32].copy_from_slice(b"JLink");
    out[64..68].copy_from_slice(&VENDOR);
    let mut pos = 70;
    for (kind, bytes) in [(0x18, &[0u8; 4][..]), (0x2d, mac.as_slice())] {
        let total = 8 + bytes.len();
        out[pos..pos + 2].copy_from_slice(&[0x1a, total as u8]);
        out[pos + 2..pos + 6].copy_from_slice(&VENDOR);
        out[pos + 6..pos + 8].copy_from_slice(&[kind, (total - 6) as u8]);
        out[pos + 8..pos + total].copy_from_slice(bytes);
        pos += total;
    }
    out[68..70].copy_from_slice(&((pos - 70) as u16).to_be_bytes());
    out
}

// Independent wire encoding of the network fields. CRC-16/XMODEM,
// then bit reversal and inversion. No third-party client image or template.
fn parameters(link: Link, ip: Ipv4Addr) -> [u8; 23] {
    let mut p = [0; 23];
    p[2..4].copy_from_slice(&[0x13, 0x11]);
    for (slot, value) in p[5..21].as_chunks_mut::<4>().0.iter_mut().zip([
        ip.octets(),
        link.mask,
        link.gateway,
        link.dns,
    ]) {
        slot.copy_from_slice(&value);
    }
    let mut crc = 0u16;
    for b in &p[..21] {
        crc ^= (*b as u16) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    p[21..].copy_from_slice(&crc.to_be_bytes());
    p.map(|v| !v.reverse_bits())
}

impl Exchange {
    pub fn new(link: Link, ip: Ipv4Addr, name: String, secret: Secret) -> Result<Self, Failure> {
        if name.is_empty() || name.len() > 255 || secret.is_empty() || secret.len() > 2560 {
            return Err(Failure::Credentials);
        }
        if link.mac == [0; 6] || link.mac[0] & 1 != 0 {
            return Err(Failure::Unsupported);
        }
        Ok(Self {
            local: link.mac,
            peer: None,
            name,
            secret: Some(secret),
            params: parameters(link, ip),
            phase: Phase::Start,
            replies: 0,
        })
    }
    fn frame(&self, kind: u8, body: &[u8]) -> Frame {
        let mut f = Zeroizing::new(vec![0; 1000]);
        f[..6].copy_from_slice(&self.peer.unwrap_or(GROUP));
        f[6..12].copy_from_slice(&self.local);
        f[12..16].copy_from_slice(&[0x88, 0x8e, 1, kind]);
        f[16..18].copy_from_slice(&(body.len() as u16).to_be_bytes());
        let end = 18 + body.len();
        f[18..end].copy_from_slice(body);
        let mut attributes = extension(self.local);
        attributes[..23].copy_from_slice(&self.params);
        f[end..end + attributes.len()].copy_from_slice(&attributes);
        f
    }
    pub fn start(&self) -> Frame {
        self.frame(1, &[])
    }
    pub fn logoff(&self) -> Frame {
        self.frame(2, &[])
    }
    pub fn receive(&mut self, f: &[u8]) -> Result<Action, Failure> {
        if f.len() < 22
            || f[..6] != self.local
            || f[6..12] == self.local
            || f[6] & 1 != 0
            || f[6..12] == [0; 6]
            || f[12..14] != [0x88, 0x8e]
            || !matches!(f[14], 1..=3)
            || (f[15] != 0 && !(f[15] == 1 && f[18] == 3))
        {
            return Ok(Action::Ignore);
        }
        let mut src = [0; 6];
        src.copy_from_slice(&f[6..12]);
        let len = u16::from_be_bytes([f[16], f[17]]) as usize;
        if self.peer.is_some_and(|p| p != src)
            || len < 4
            || len > f.len() - 18
            || f[16..18] != f[20..22]
        {
            return Ok(Action::Ignore);
        }
        let id = f[19];
        // The JNU wired authenticator counts its extension in both length
        // fields. Keep the standard result and only the observed v1 format.
        // Never interpret or log the trailing data.
        let extended_success =
            f[14] == 1 && f[15] == 0 && len == JNU_SUCCESS_LEN && f.len() == 18 + len;
        match f[18] {
            3 if self.phase == Phase::Response(id) && (len == 4 || extended_success) => {
                self.secret = None;
                self.phase = Phase::Online;
                return Ok(Action::Accepted);
            }
            4 if self.peer.is_some() && len == 4 => return Err(Failure::Rejected),
            1 if len >= 5 && self.phase != Phase::Online => (),
            _ => return Ok(Action::Ignore),
        }
        let mut body = Zeroizing::new(Vec::with_capacity(22 + self.name.len()));
        body.extend_from_slice(&[2, id, 0, 0, f[22]]);
        match f[22] {
            1 if matches!(self.phase, Phase::Start | Phase::Identity) => {
                self.peer = Some(src);
                self.phase = Phase::Identity;
            }
            4 if matches!(self.phase, Phase::Identity | Phase::Response(_))
                && len >= 22
                && f[23] == 16 =>
            {
                let secret = self.secret.as_ref().ok_or(Failure::Credentials)?;
                let mut input = Zeroizing::new(Vec::with_capacity(secret.len() + 17));
                input.push(id);
                input.extend_from_slice(secret);
                input.extend_from_slice(&f[24..40]);
                body.push(16);
                body.resize(22, 0);
                // SAFETY: Windows CNG computes the EAP-MD5 response for this
                // account. Input is bounded above and output has exactly 16 bytes.
                if unsafe {
                    BCryptHash(
                        BCRYPT_MD5_ALG_HANDLE,
                        std::ptr::null(),
                        0,
                        input.as_ptr(),
                        input.len() as u32,
                        body[6..].as_mut_ptr(),
                        16,
                    )
                } < 0
                {
                    return Err(Failure::Algorithm);
                }
                self.phase = Phase::Response(id);
            }
            _ => return Ok(Action::Ignore),
        }
        self.replies += 1;
        if self.replies > 6 {
            return Err(Failure::Timeout);
        }
        body.extend_from_slice(self.name.as_bytes());
        let len = (body.len() as u16).to_be_bytes();
        body[2..4].copy_from_slice(&len);
        let reply = self.frame(0, &body);
        Ok(if f[22] == 1 {
            Action::Identity(reply)
        } else {
            Action::Challenge(reply)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Exchange {
        Exchange::new(
            Link {
                mac: [2, 1, 2, 3, 4, 5],
                ..Default::default()
            },
            Ipv4Addr::new(192, 0, 2, 99),
            "example".into(),
            Zeroizing::new(b"test-only".to_vec()),
        )
        .unwrap()
    }
    fn incoming(code: u8, id: u8, data: &[u8]) -> Vec<u8> {
        let [hi, lo] = u16::try_from(4 + data.len()).unwrap().to_be_bytes();
        let mut v = vec![
            2, 1, 2, 3, 4, 5, 2, 6, 7, 8, 9, 10, 0x88, 0x8e, 1, 0, hi, lo, code, id, hi, lo,
        ];
        v.extend_from_slice(data);
        v
    }
    #[test]
    fn offline_conversation() {
        let mut x = demo();
        let start = x.start();
        assert_eq!(&start[..6], &GROUP);
        assert_eq!(start[15], 1);
        assert_eq!(&start[18 + 90..18 + 96], &[2, 1, 2, 3, 4, 5]);
        assert_eq!(&start[18 + 68..18 + 70], &26u16.to_be_bytes());
        assert_eq!(
            &start[23..27]
                .iter()
                .map(|v| !v.reverse_bits())
                .collect::<Vec<_>>(),
            &[192, 0, 2, 99]
        );
        let Action::Identity(id) = x.receive(&incoming(1, 1, &[1])).unwrap() else {
            panic!()
        };
        assert_eq!(&id[23..30], b"example");
        let mut req = vec![4, 16];
        req.extend(0..16);
        let Action::Challenge(ch) = x.receive(&incoming(1, 2, &req)).unwrap() else {
            panic!()
        };
        assert_eq!(&ch[40..47], b"example");
        assert_eq!(
            &ch[24..40],
            &[
                243, 213, 187, 139, 25, 95, 95, 15, 145, 182, 112, 9, 129, 176, 13, 178
            ]
        );
        assert!(matches!(
            x.receive(&incoming(3, 1, &[])),
            Ok(Action::Ignore)
        ));
        assert!(matches!(
            x.receive(&incoming(3, 2, &[])),
            Ok(Action::Accepted)
        ));
        assert!(x.secret.is_none());
        assert_eq!(x.logoff()[15], 2);
    }
    #[test]
    fn ignore_truncation_out_of_order_and_other_senders() {
        let mut x = demo();
        let mut req = vec![4, 16];
        req.extend(0..16);
        let mut ch = incoming(1, 2, &req);
        assert!(matches!(x.receive(&ch), Ok(Action::Ignore)));
        assert!(matches!(
            x.receive(&incoming(3, 2, &[])),
            Ok(Action::Ignore)
        ));
        x.receive(&incoming(1, 1, &[1])).unwrap();
        for i in 0..ch.len() {
            assert!(matches!(x.receive(&ch[..i]), Ok(Action::Ignore)))
        }
        ch[10] ^= 1;
        assert!(matches!(x.receive(&ch), Ok(Action::Ignore)));
        assert!(matches!(
            x.receive(&incoming(4, 1, &[])),
            Err(Failure::Rejected)
        ));
    }
    fn after_challenge() -> Exchange {
        let mut x = demo();
        assert!(matches!(
            x.receive(&incoming(1, 1, &[1])),
            Ok(Action::Identity(_))
        ));
        let mut req = vec![4, 16];
        req.extend(0..16);
        assert!(matches!(
            x.receive(&incoming(1, 2, &req)),
            Ok(Action::Challenge(_))
        ));
        x
    }

    #[test]
    fn wired_extended_success_completes_only_the_current_exchange() {
        // Synthetic suffix: only the framing and lengths were observed.
        let success = incoming(3, 2, &[0; 253]);
        assert_eq!(success.len(), 275);
        assert_eq!(&success[16..18], &[1, 1]);
        assert_eq!(&success[20..22], &[1, 1]);
        let mut x = demo();
        assert!(matches!(x.receive(&success), Ok(Action::Ignore)));
        x.receive(&incoming(1, 1, &[1])).unwrap();
        assert!(matches!(x.receive(&success), Ok(Action::Ignore)));

        let mut x = after_challenge();
        assert!(matches!(x.receive(&success), Ok(Action::Accepted)));
        assert!(x.secret.is_none());
        assert!(matches!(x.receive(&success), Ok(Action::Ignore)));
    }

    #[test]
    fn extended_success_rejects_wrong_peer_id_and_invalid_framing() {
        let mut x = after_challenge();
        let success = incoming(3, 2, &[0; 253]);
        for i in 0..success.len() {
            assert!(matches!(x.receive(&success[..i]), Ok(Action::Ignore)));
        }
        for at in [0, 11, 15, 17, 19, 21] {
            let mut invalid = success.clone();
            invalid[at] ^= 1;
            assert!(matches!(x.receive(&invalid), Ok(Action::Ignore)));
        }
        let mut other_version = success.clone();
        other_version[14] = 2;
        assert!(matches!(x.receive(&other_version), Ok(Action::Ignore)));
        let mut extra_bytes = success.clone();
        extra_bytes.push(0);
        assert!(matches!(x.receive(&extra_bytes), Ok(Action::Ignore)));
        for extra in [1, 252, 254] {
            assert!(matches!(
                x.receive(&incoming(3, 2, &vec![0; extra])),
                Ok(Action::Ignore)
            ));
        }
        assert!(x.secret.is_some());
        assert!(matches!(
            x.receive(&incoming(4, 2, &[])),
            Err(Failure::Rejected)
        ));
    }

    #[test]
    fn bound_repeated_identity_requests() {
        let mut x = demo();
        for _ in 0..6 {
            x.receive(&incoming(1, 1, &[1])).unwrap();
        }
        assert!(matches!(
            x.receive(&incoming(1, 1, &[1])),
            Err(Failure::Timeout)
        ));
    }
}
