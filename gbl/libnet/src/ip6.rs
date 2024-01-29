// Copyright 2024, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use net_defs::{Ip6Header, Ip6PseudoHeader, IP_PROTOCOL_TYPE_ICMP6, IP_PROTOCOL_TYPE_TCP};
use zerocopy::{AsBytes, Ref};

use crate::{Icmp6Packet, TcpPacket};

#[derive(Default)]
pub struct InternetChecksum {
    sum: u32,
    size: usize,
}

impl InternetChecksum {
    /// Updates the u16 sum with the input data.
    fn update(&mut self, data: &[u8]) {
        let (mut idx, mut sum) = match (self.size & 1) == 0 {
            true => (0, 0),                                     // First byte at even position.
            _ => (1, (*data.get(0).unwrap_or(&0) as u32) << 8), // First byte at odd position.
        };
        while idx + 1 < data.len() {
            sum += data[idx] as u32;
            sum += (data[idx + 1] as u32) << 8;
            idx += 2;
        }
        self.sum += sum + *data.get(idx).unwrap_or(&0) as u32;
        self.size += data.len();
    }

    /// Finalizes and computes the final check sum.
    fn finalize(&mut self) -> u16 {
        // Add carry-in bits;
        let mut sum = (self.sum >> 16) + (self.sum & 0xffff);
        *self = Default::default();
        // In case another carry-in is generated.
        sum = (sum >> 16) + (sum & 0xffff);
        ((!sum) & 0xffff) as u16
    }
}

pub(crate) struct Ip6Packet<'a>(pub &'a [u8]);

impl<'a> Ip6Packet<'a> {
    /// Parses the Ip6 header.
    pub fn header(&self) -> Option<&Ip6Header> {
        Ref::<_, Ip6Header>::new_from_prefix(&self.0[..]).map(|(v, _)| v.into_ref())
    }

    /// Returns the payload length.
    pub fn payload_length(&self) -> Option<usize> {
        u16::from_be(self.header()?.payload_length).try_into().ok()
    }

    /// Computes Ip6 checksum.
    pub fn checksum(&self) -> Option<u16> {
        let header = self.header()?;
        let pseudo_header = Ip6PseudoHeader {
            src_addr: header.src_addr,
            dst_addr: header.dst_addr,
            length: header.payload_length as u32,
            zero: [0u8; 3],
            next_header_type: header.next_header_type,
        };
        let pseudo_header_slice = pseudo_header.as_bytes();
        let mut checksum: InternetChecksum = Default::default();
        checksum.update(pseudo_header_slice.as_bytes());
        checksum.update(self.0.get(pseudo_header_slice.len()..)?.get(..self.payload_length()?)?);
        Some(checksum.finalize())
    }

    /// Verifies checksum.
    pub fn verify_checksum(&self) -> bool {
        self.checksum().unwrap_or(1) == 0
    }

    /// Parses into higher level network packets.
    pub fn parse(self) -> Option<(&'a Ip6Header, Ip6Payload<'a>)> {
        let payload_len = self.payload_length()?;
        let (header, payload) =
            Ref::<_, Ip6Header>::new_from_prefix(self.0).map(|(v, r)| (v.into_ref(), r))?;
        let payload = payload.get(..payload_len)?;
        match header.next_header_type {
            v if v == IP_PROTOCOL_TYPE_ICMP6 => {
                Some((header, Ip6Payload::Icmp6(Icmp6Packet(payload))))
            }
            v if v == IP_PROTOCOL_TYPE_TCP => Some((header, Ip6Payload::Tcp(TcpPacket(payload)))),
            _ => None,
        }
    }

    /// Parse as a specific type of payload.
    pub fn parse_as<T: TryFrom<Ip6Payload<'a>>>(self) -> Option<(&'a Ip6Header, T)> {
        let (hdr, payload) = self.parse()?;
        Some((hdr, TryInto::<T>::try_into(payload).ok()?))
    }
}

pub enum Ip6Payload<'a> {
    Icmp6(Icmp6Packet<'a>),
    Tcp(TcpPacket<'a>),
}

impl<'a> TryFrom<Ip6Payload<'a>> for Icmp6Packet<'a> {
    type Error = ();

    fn try_from(val: Ip6Payload<'a>) -> Result<Icmp6Packet<'a>, Self::Error> {
        match val {
            Ip6Payload::Icmp6(v) => Ok(v),
            _ => Err(()),
        }
    }
}

impl<'a> TryFrom<Ip6Payload<'a>> for TcpPacket<'a> {
    type Error = ();

    fn try_from(val: Ip6Payload<'a>) -> Result<TcpPacket<'a>, Self::Error> {
        match val {
            Ip6Payload::Tcp(v) => Ok(v),
            _ => Err(()),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::ethernet::EthernetPacket;

    const TEST_ICMP_PACKET: &[u8; 118] = b"RT\x00\x124V\x86\x09b\x8bz\x0f\x86\xdd`\x0d\xa1\x1f\x00@:@\xfe\x80\x00\x00\x00\x00\x00\x00\x84\x09b\xff\xfe\x8bz\x0f\xfe\x80\x00\x00\x00\x00\x00\x00PT\x00\xff\xfe\x124V\x80\x00\xf3{?\x94\xf7@|9\xbce\x00\x00\x00\x00v_\x07\x00\x00\x00\x00\x00\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !\"#$%&'()*+,-./01234567";

    const TEST_TCP_PACKET: &[u8; 105] = b"\x86\x09b\x8bz\x0fRT\x00\x124V\x86\xdd`\x00\x00\x00\x003\x06@\xfe\x80\x00\x00\x00\x00\x00\x00PT\x00\xff\xfe\x124V\xfe\x80\x00\x00\x00\x00\x00\x00\x84\x09b\xff\xfe\x8bz\x0f\x15\xb2\xdf\xb0\xfd\xec\xf9\x91\x1e$\xd2vP\x18\x80\x00\x876\x00\x00INFOpartition-size:zircon_r: NA";

    #[test]
    fn ip6_checksum() {
        // Even size.
        let (_, ip6) = EthernetPacket(&TEST_ICMP_PACKET[..]).parse_as::<Ip6Packet>().unwrap();
        assert!(ip6.verify_checksum());
        // Odd size.
        let (_, ip6) = EthernetPacket(&TEST_TCP_PACKET[..]).parse_as::<Ip6Packet>().unwrap();
        assert!(ip6.verify_checksum());
    }

    #[test]
    fn tcp_parse() {
        let ether = EthernetPacket(&TEST_TCP_PACKET[..]);
        let (_, ip6_packet) = ether.parse_as::<Ip6Packet>().unwrap();
        let (_, _) = ip6_packet.parse_as::<TcpPacket>().unwrap();
    }

    #[test]
    fn icmp_parse() {
        let ether = EthernetPacket(&TEST_ICMP_PACKET[..]);
        let (_, ip6_packet) = ether.parse_as::<Ip6Packet>().unwrap();
        let (_, _) = ip6_packet.parse_as::<Icmp6Packet>().unwrap();
    }
}
