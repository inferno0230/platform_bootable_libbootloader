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

use crate::pool::ScopedToken;
use crate::{EthernetPacket, FramePool, Interface, Ip6Packet, NetworkDevice};
use net_defs::{
    EthernetHeader, Ip6Addr, Ip6Header, MacAddr, ETHERNET_PROTOCOL_TYPE_IP6,
    ICMP6_TYPE_NEIGHBOR_ADVERTISEMENT, ICMP6_TYPE_NEIGHBOR_SOLICITATION, IP_PROTOCOL_TYPE_ICMP6,
};
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

pub(crate) struct Icmp6Packet<'a>(pub &'a [u8]);

impl<'a> Icmp6Packet<'a> {
    /// Parses the packet data structure.
    pub fn packet(&self) -> Option<&net_defs::Icmp6Packet> {
        Ref::<_, net_defs::Icmp6Packet>::new_from_prefix(&self.0[..]).map(|(v, _)| v.into_ref())
    }

    /// Returns the `type` field.
    pub fn r#type(&self) -> Option<u8> {
        Some(self.packet()?.type_)
    }

    /// Returns the target address.
    pub fn target_address(&self) -> Option<Ip6Addr> {
        Some(self.packet()?.target_address)
    }
}

// Following defines the packet structure for a reply to a ICMP6 Neighbor Solicitation

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
struct Icmp6NsReplyOption {
    pub r#type: u8,
    pub length: u8,
    pub link_layer_address: MacAddr,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
struct Icmp6NsReplyFrame {
    pub ethernet_header: EthernetHeader,
    pub ip6_header: Ip6Header,
    pub icmp6_packet: net_defs::Icmp6Packet,
    pub icmp6_option: Icmp6NsReplyOption,
}

impl<'a, 'b> Interface<'a, 'b> {
    // Process ICMPv6 Neighbor Solicitation request.
    //
    // Returns Some(()) if a reply is sent.
    pub(crate) fn handle_icmp6_neighbor_solicitation(
        &mut self,
        frame_token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool<'a>,
        net_dev: &mut impl NetworkDevice,
    ) -> Option<()> {
        let ether_packet = EthernetPacket(frame_pool.rx_frames[frame_token.id()].unpack()?.1);
        let (eth_hdr, ip6_packet) = ether_packet.parse_as::<Ip6Packet>()?;
        let (ip6_hdr, icmp6_packet) = ip6_packet.parse_as::<Icmp6Packet>()?;
        if icmp6_packet.r#type()? != ICMP6_TYPE_NEIGHBOR_SOLICITATION
            || icmp6_packet.target_address()? != self.ip6_addr
        {
            return None;
        }

        let icmp6_reply =
            Ref::<_, Icmp6NsReplyFrame>::new_from_prefix(&mut frame_pool.tx_frame[..])?
                .0
                .into_mut();
        *icmp6_reply = Icmp6NsReplyFrame {
            ethernet_header: EthernetHeader {
                dest_mac: eth_hdr.src_mac,
                src_mac: self.mac_addr,
                protocol_or_length: u16::to_be(ETHERNET_PROTOCOL_TYPE_IP6),
            },
            ip6_header: Ip6Header {
                version_class_flow: 0x00000060, // Ip6
                payload_length: u16::to_be(
                    (size_of::<net_defs::Icmp6Packet>() + size_of::<Icmp6NsReplyOption>()) as u16,
                ),
                next_header_type: IP_PROTOCOL_TYPE_ICMP6,
                hop_limit: 0xff, // Set to max.
                src_addr: self.ip6_addr,
                dst_addr: ip6_hdr.src_addr,
            },
            icmp6_packet: net_defs::Icmp6Packet {
                type_: ICMP6_TYPE_NEIGHBOR_ADVERTISEMENT,
                code: 0,
                checksum: 0, // Update later.
                // Not a router | solicit | override
                rounter_solicited_override_flag: 0x60,
                reserved: [0u8; 3],
                target_address: self.ip6_addr,
            },
            icmp6_option: Icmp6NsReplyOption {
                r#type: 2, // Target link layer address type.
                length: 1, // 1 represents 8 bytes.
                link_layer_address: self.mac_addr,
            },
        };
        icmp6_reply.icmp6_packet.checksum =
            Ip6Packet(&icmp6_reply.as_bytes()[size_of::<EthernetHeader>()..]).checksum()?;
        net_dev.send_frame(icmp6_reply.as_bytes_mut());
        Some(())
    }
}
