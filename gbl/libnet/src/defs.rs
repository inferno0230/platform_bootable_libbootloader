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

use zerocopy::{AsBytes, FromBytes, FromZeroes};

/// Ethernet MAC address
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct MacAddr {
    pub addr: [u8; 6usize],
}

/// Ip6 address
#[repr(C)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Ip6Addr {
    pub addr: [u8; 16usize],
}

/// Ethernet protocol code
#[repr(u16)]
pub enum EthernetProtocol {
    Ip6 = 0x86dd,
}

/// Ethernet header format
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct EthernetHeader {
    pub dest_mac: MacAddr,
    pub src_mac: MacAddr,
    pub protocol_or_length: u16,
}

/// IP protocol code.
#[repr(u8)]
pub enum IpProtocol {
    Tcp = 0x06,
    Icmp6 = 0x3a,
}

/// Ipv4 header.
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Ip4Header {
    pub version_ihl: u8,
    pub dscp_ecn: u8,
    pub total_length: u16,
    pub id: u16,
    pub fragment_off: u16,
    pub ttl: u8,
    pub protocol: u8,
    pub checksum: u16,
    pub src_addr: u32,
    pub dst_addr: u32,
}

/// Ipv4 pseudo header.
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Ip4PseudoHeader {
    pub src_addr: u32,
    pub dst_addr: u32,
    pub reserved: u8,
    pub protocol: u8,
    pub length: u16,
}

/// Ipv6 header.
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Ip6Header {
    pub version_class_flow: u32,
    pub payload_length: u16,
    pub next_header_type: u8,
    pub hop_limit: u8,
    pub src_addr: Ip6Addr,
    pub dst_addr: Ip6Addr,
}

/// Ipv6 pseudo header
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Ip6PseudoHeader {
    pub src_addr: Ip6Addr,
    pub dst_addr: Ip6Addr,
    pub length: u32,
    pub zero: [u8; 3usize],
    pub next_header_type: u8,
}

/// Icmp packet format.
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct Icmp6Packet {
    pub type_: u8,
    pub code: u8,
    pub checksum: u16,
    pub rounter_solicited_override_flag: u8,
    pub reserved: [u8; 3usize],
    pub target_address: Ip6Addr,
}

#[repr(u8)]
pub enum Icmp6Type {
    NeighborSolicitation = 135,
    NeighborAdvertisement = 136,
}

pub const ICMP6_TYPE_NEIGHBOR_SOLICITATION: ICMP6_TYPE = 135;
pub const ICMP6_TYPE_NEIGHBOR_ADVERTISEMENT: ICMP6_TYPE = 136;
pub type ICMP6_TYPE = u8;
pub const TCP_FLAGS_FIN: TCP_FLAGS = 1;
pub const TCP_FLAGS_SYN: TCP_FLAGS = 2;
pub const TCP_FLAGS_RST: TCP_FLAGS = 4;
pub const TCP_FLAGS_PUSH: TCP_FLAGS = 8;
pub const TCP_FLAGS_ACK: TCP_FLAGS = 16;
pub const TCP_FLAGS_URG: TCP_FLAGS = 32;
pub const TCP_FLAGS_ECE: TCP_FLAGS = 64;
pub const TCP_FLAGS_CWR: TCP_FLAGS = 128;
pub type TCP_FLAGS = u8;
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct TcpHeader {
    pub src_port: u16,
    pub dst_port: u16,
    pub sequence: u32,
    pub ack: u32,
    pub header_length: u8,
    pub flags: u8,
    pub window: u16,
    pub checksum: u16,
    pub urgent: u16,
}
pub const TCP_OPTION_END: TCP_OPTION = 0;
pub const TCP_OPTION_NOOP: TCP_OPTION = 1;
pub const TCP_OPTION_MSS: TCP_OPTION = 2;
pub const TCP_OPTION_SACK_PERMITTED: TCP_OPTION = 4;
pub const TCP_OPTION_SACK: TCP_OPTION = 5;
pub type TCP_OPTION = u8;
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct TcpOptionHeader {
    pub option_type: u8,
    pub option_length: u8,
}
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct TcpOptionSack {
    pub left: u32,
    pub right: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone, PartialEq, AsBytes, FromBytes, FromZeroes)]
pub struct UdpHeader {
    pub src_port: u16,
    pub dst_port: u16,
    pub length: u16,
    pub checksum: u16,
}
