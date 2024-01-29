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

use net_defs::{EthernetHeader, ETHERNET_PROTOCOL_TYPE_IP6};
use zerocopy::Ref;

use crate::Ip6Packet;

pub(crate) struct EthernetPacket<'a>(pub &'a [u8]);

impl<'a> EthernetPacket<'a> {
    /// Get the payload part of the ethernet frame.
    pub fn parse(self) -> Option<(&'a EthernetHeader, EthernetPayload<'a>)> {
        let (header, payload) =
            Ref::<_, EthernetHeader>::new_from_prefix(self.0).map(|(v, r)| (v.into_ref(), r))?;
        let proto = u16::from_be(header.protocol_or_length);
        match proto {
            v if v == ETHERNET_PROTOCOL_TYPE_IP6 => {
                Some((header, EthernetPayload::Ip6(Ip6Packet(payload))))
            }
            _ => None,
        }
    }

    /// Parse as a specific type of payload.
    pub fn parse_as<T: TryFrom<EthernetPayload<'a>>>(self) -> Option<(&'a EthernetHeader, T)> {
        let (hdr, payload) = self.parse()?;
        Some((hdr, TryInto::<T>::try_into(payload).ok()?))
    }
}

pub enum EthernetPayload<'a> {
    Ip6(Ip6Packet<'a>),
}

impl<'a> TryFrom<EthernetPayload<'a>> for Ip6Packet<'a> {
    type Error = ();

    fn try_from(val: EthernetPayload<'a>) -> Result<Ip6Packet<'a>, Self::Error> {
        match val {
            EthernetPayload::Ip6(v) => Ok(v),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const TEST_TCP_PACKET: &[u8; 105] = b"\x86\x09b\x8bz\x0fRT\x00\x124V\x86\xdd`\x00\x00\x00\x003\x06@\xfe\x80\x00\x00\x00\x00\x00\x00PT\x00\xff\xfe\x124V\xfe\x80\x00\x00\x00\x00\x00\x00\x84\x09b\xff\xfe\x8bz\x0f\x15\xb2\xdf\xb0\xfd\xec\xf9\x91\x1e$\xd2vP\x18\x80\x00\x876\x00\x00INFOpartition-size:zircon_r: NA";

    #[test]
    fn ip6_parse() {
        assert!(EthernetPacket(&TEST_TCP_PACKET[..]).parse_as::<Ip6Packet>().is_some());
    }
}
