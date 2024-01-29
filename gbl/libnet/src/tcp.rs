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

use core::mem::size_of;
use net_defs::{TcpHeader, TCP_OPTION_END, TCP_OPTION_MSS, TCP_OPTION_NOOP};

use zerocopy::Ref;

/// Helper data structure for parsing a TCP packet.
pub(crate) struct TcpPacket<'a>(pub &'a [u8]);

impl<'a> TcpPacket<'a> {
    pub fn header(&self) -> Option<&TcpHeader> {
        Ref::<_, TcpHeader>::new_from_prefix(&self.0[..]).map(|(v, _)| v.into_ref())
    }

    /// Parses the packet into TCP header, payload offset and payload.
    pub fn parse(&self) -> Option<(&'a TcpHeader, &'a [u8])> {
        let (header_bytes, payload) = self.0.split_at(self.header_total_length()?);
        Some((
            Ref::<_, TcpHeader>::new_from_prefix(&header_bytes[..]).map(|(v, _)| v.into_ref())?,
            payload,
        ))
    }

    // Computes the header length from the header.
    fn header_total_length(&self) -> Option<usize> {
        Some(4 * ((self.header()?.header_length as usize) >> 4))
    }

    /// Finds and returns the bytes of a given TCP option type.
    fn find_tcp_option(&self, option_type: u8) -> Option<&'a [u8]> {
        let mut option_bytes = self.0.get(size_of::<TcpHeader>()..self.header_total_length()?)?;
        loop {
            let this_type = *option_bytes.get(0)?;
            match this_type {
                v if v == TCP_OPTION_END => {
                    break;
                }
                v if v == TCP_OPTION_NOOP => {
                    option_bytes = option_bytes.get(1..)?;
                    continue;
                }
                _ => {
                    let length = (*option_bytes.get(1)? as usize).checked_sub(2)?;
                    let option = option_bytes.get(2..)?.get(..length)?;
                    if this_type == option_type {
                        return Some(option);
                    }
                    option_bytes = option_bytes.get(2..)?.get(length..)?;
                }
            }
        }
        None
    }

    /// Finds and returns the TCP maximum segment size option from the header.
    pub fn maximum_segment_size(&self) -> Option<u16> {
        match self.find_tcp_option(TCP_OPTION_MSS) {
            Some(v) if v.len() == 2 => Some(u16::from_be_bytes([v[0], v[1]])),
            _ => None,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{EthernetPacket, Ip6Packet};

    const TEST_TCP_PACKET: &[u8; 105] = b"\x86\x09b\x8bz\x0fRT\x00\x124V\x86\xdd`\x00\x00\x00\x003\x06@\xfe\x80\x00\x00\x00\x00\x00\x00PT\x00\xff\xfe\x124V\xfe\x80\x00\x00\x00\x00\x00\x00\x84\x09b\xff\xfe\x8bz\x0f\x15\xb2\xdf\xb0\xfd\xec\xf9\x91\x1e$\xd2vP\x18\x80\x00\x876\x00\x00INFOpartition-size:zircon_r: NA";

    const TEST_TCP_SYN_PACKET: &[u8] = b"RT\x00\x124V\x86\x09b\x8bz\x0f\x86\xdd`\x00\xd5\xad\x00(\x06@\xfe\x80\x00\x00\x00\x00\x00\x00\x84\x09b\xff\xfe\x8bz\x0f\xfe\x80\x00\x00\x00\x00\x00\x00PT\x00\xff\xfe\x124V\xdf\xb0\x15\xb2\x1e$\xd2_\x00\x00\x00\x00\xa0\x02\xfd \x02d\x00\x00\x02\x04\x05\xa0\x04\x02\x08\x0age\x1a\xe1\x00\x00\x00\x00\x01\x03\x03\x07";

    #[test]
    fn tcp_parse() {
        let ether = EthernetPacket(&TEST_TCP_PACKET[..]);
        let (_, ip6_packet) = ether.parse_as::<Ip6Packet>().unwrap();
        let (_, tcp_packet) = ip6_packet.parse_as::<TcpPacket>().unwrap();
        assert_eq!(tcp_packet.parse().unwrap().1, b"INFOpartition-size:zircon_r: NA");
    }

    #[test]
    fn find_maximum_segment_size() {
        let ether = EthernetPacket(&TEST_TCP_SYN_PACKET[..]);
        let (_, ip6_packet) = ether.parse_as::<Ip6Packet>().unwrap();
        let (_, tcp_packet) = ip6_packet.parse_as::<TcpPacket>().unwrap();
        assert_eq!(tcp_packet.maximum_segment_size().unwrap(), 1440);
    }

    #[test]
    fn find_maximum_segment_size_none() {
        let ether = EthernetPacket(&TEST_TCP_PACKET[..]);
        let (_, ip6_packet) = ether.parse_as::<Ip6Packet>().unwrap();
        let (_, tcp_packet) = ip6_packet.parse_as::<TcpPacket>().unwrap();
        assert!(tcp_packet.maximum_segment_size().is_none());
    }
}
