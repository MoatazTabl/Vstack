//! What Windows tells about each packet of a program.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Debug, PartialEq)]
pub struct Packet {
    pub process: u32,
    pub down: u64,
    pub up: u64,
}

/// From an event of the provider `Microsoft-Windows-Kernel-Network`, by its number. Nothing if that is of another
/// kind, or if the packet stays inside this computer.
pub fn read(number: u16, data: &[u8]) -> Option<Packet> {
    // TCP and UDP, first over IPv4, then over IPv6.
    let (is_up, is_v4) = match number {
        10 | 42 => (true, true),
        11 | 43 => (false, true),
        26 | 58 => (true, false),
        27 | 59 => (false, false),
        _ => return None,
    };
    let small = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (process, size) = (small(0)?, u64::from(small(4)?));
    let address = |place: usize| {
        Some(if is_v4 {
            let at = 8 + place * 4;
            IpAddr::from(Ipv4Addr::from(<[u8; 4]>::try_from(data.get(at..at + 4)?).ok()?))
        } else {
            let at = 8 + place * 16;
            Ipv6Addr::from(<[u8; 16]>::try_from(data.get(at..at + 16)?).ok()?).to_canonical()
        })
    };
    let (one, other) = (address(0)?, address(1)?);
    if one.is_loopback() || other.is_loopback() || one == other {
        return None;
    }
    let (down, up) = if is_up { (0, size) } else { (size, 0) };
    Some(Packet { process, down, up })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(one: &[u8], other: &[u8]) -> Vec<u8> {
        [&77_u32.to_le_bytes()[..], &1200_u32.to_le_bytes(), one, other, &[0; 20]].concat()
    }

    #[test]
    fn packets_are_read() {
        let v4 = data(&[1, 1, 1, 1], &[10, 0, 0, 1]);
        let v6 = data(&[32; 16], &[33; 16]);
        for (number, data) in [(10, &v4), (42, &v4), (26, &v6), (58, &v6)] {
            assert_eq!(read(number, data), Some(Packet { process: 77, down: 0, up: 1200 }));
            assert_eq!(read(number + 1, data), Some(Packet { process: 77, down: 1200, up: 0 }));
        }
        assert_eq!(read(12, &v4), None, "a new connection carries nothing");
        assert_eq!(read(43, &data(&[127, 0, 0, 1], &[127, 0, 0, 1])), None);
        assert_eq!(read(10, &data(&[10, 0, 0, 1], &[10, 0, 0, 1])), None);
        for end in 0..16 {
            assert_eq!(read(10, &v4[..end]), None);
        }
    }
}
