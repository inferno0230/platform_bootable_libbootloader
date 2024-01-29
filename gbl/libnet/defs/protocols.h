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

#ifndef __LIB_NET_PROTOCOLS_H__
#define __LIB_NET_PROTOCOLS_H__

#include <stdint.h>

typedef struct MacAddr {
  uint8_t addr[6];
} __attribute__((__packed__)) MacAddr;

typedef struct Ip6Addr {
  uint8_t addr[16];
} Ip6Addr;


#define ETH_PROTO_TYPE_IP4 0x0800
#define ETH_PROTO_TYPE_IP6 0x86dd
#define ETH_PROTO_TYPE_ARP 0x0806

typedef enum : uint16_t {
  IP4 = 0x0800,
  IP6 = 0x86dd,
  ARP = 0x0806,
} ETHERNET_PROTOCOL_TYPE;

// Ethernet header
struct EthernetHeader {
  MacAddr dest_mac;
  MacAddr src_mac;
  uint16_t protocol_or_length;
} __attribute__((__packed__));

#define ETHERNET_MAX_FRAME_SIZE 1518

// Address resolution protocol packet format (for IPv4 address)
struct ArpIp4Packet {
  struct EthernetHeader eth_header;
  uint16_t hardware_type;
  uint16_t protocol_type;
  uint8_t hardware_address_length;
  uint8_t protocol_address_length;
  uint16_t opereation;
  MacAddr sender_mac;
  uint32_t sender_ip4;
  MacAddr target_mac;
  uint32_t target_ip4;
} __attribute__((__packed__));

#define IP_PROTO_TCP 6
#define IP_PROTO_UDP 17
#define IP_PROTO_ICMP6 0x3a

typedef enum : uint8_t {
  ICMP6 = 0x3a,
  TCP = 6,
} IP_PROTOCOL_TYPE;

#define IP4_FLAGS_DONT_FRAGMENT 0x4000

#define ICMP6_NEIGHBOR_SOLICITATION 135
#define ICMP6_NEIGHBOR_ADVERTISEMENT 136

// IPv4 header.
struct Ip4Header {
  uint8_t version_ihl;
  uint8_t dscp_ecn;
  uint16_t total_length;
  uint16_t id;
  uint16_t fragment_off;
  uint8_t ttl;
  uint8_t protocol;
  uint16_t checksum;
  uint32_t src_addr;
  uint32_t dst_addr;
} __attribute__((__packed__));

// IPv4 Pseudo header for checksum computation.
struct Ip4PseudoHeader {
  uint32_t src_addr;
  uint32_t dst_addr;
  uint8_t reserved;
  uint8_t protocol;
  uint16_t length;
} __attribute__((__packed__));

// IPv6 header.
struct Ip6Header {
  uint32_t version_class_flow;
  uint16_t payload_length;
  uint8_t next_header_type;
  uint8_t hop_limit;
  Ip6Addr src_addr;
  Ip6Addr dst_addr;
} __attribute__((__packed__));

// IPv6 Pseudo header for checksum computation.
struct Ip6PseudoHeader {
  Ip6Addr src_addr;
  Ip6Addr dst_addr;
  uint32_t length;
  uint8_t zero[3];
  uint8_t next_header_type;
} __attribute__((__packed__));

// ICMPv6 packet
struct Icmp6Packet {
  uint8_t type;
  uint8_t code;
  uint16_t checksum;
  uint8_t rounter_solicited_override_flag;
  uint8_t reserved[3];
  Ip6Addr target_address;
} __attribute__((__packed__));

typedef enum : uint8_t {
  NEIGHBOR_SOLICITATION = 135,
  NEIGHBOR_ADVERTISEMENT = 136,
} ICMP6_TYPE;

typedef enum : uint8_t {
  FIN = 0x01,
  SYN = 0x02,
  RST = 0x04,
  PUSH = 0x08,
  ACK = 0x10,
  URG = 0x20,
  ECE = 0x40,
  CWR = 0x80,
} TCP_FLAGS;

#define MAX_TCP_HEADER_SIZE 60

// TCP header (without options)
struct TcpHeader {
  uint16_t src_port;
  uint16_t dst_port;
  uint32_t sequence;
  uint32_t ack;
  uint8_t header_length;
  uint8_t flags;
  uint16_t window;
  uint16_t checksum;
  uint16_t urgent;
} __attribute__((__packed__));

#define TCP_OPT_END 0x00
#define TCP_OPT_KIND_NOOP 0x01
#define TCP_OPT_KIND_MSS 0x02
#define TCP_OPT_KIND_SACK_PERMITTED 0x04
#define TCP_OPT_KIND_SACK 0x05


typedef enum : uint8_t {
  END = 0x00,
  NOOP = 0x01,
  MSS = 0x02,
  SACK_PERMITTED = 0x04,
  SACK = 0x05,
} TCP_OPTION;

// TCP option header
struct TcpOptionHeader {
  uint8_t option_type;
  uint8_t option_length;
} __attribute__((__packed__));

// TCP option data for selective acknowledgement.
// Used during packet loss.
struct TcpOptionSack {
  uint32_t left;
  uint32_t right;
} __attribute__((__packed__));

struct UdpHeader {
  uint16_t src_port;
  uint16_t dst_port;
  uint16_t length;
  uint16_t checksum;
};

#endif  // __LIB_FASTBOOT_TCP_NETWORK_PROTOCOL_H_