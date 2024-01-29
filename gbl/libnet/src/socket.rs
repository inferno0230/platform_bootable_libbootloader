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
use net_defs::{
    EthernetHeader, Ip6Addr, Ip6Header, TcpHeader, TcpOptionHeader, TcpOptionSack,
    ETHERNET_PROTOCOL_TYPE_IP6, IP_PROTOCOL_TYPE_TCP, TCP_FLAGS_ACK, TCP_FLAGS_FIN, TCP_FLAGS_PUSH,
    TCP_FLAGS_RST, TCP_FLAGS_SYN, TCP_OPTION_MSS, TCP_OPTION_SACK, TCP_OPTION_SACK_PERMITTED,
};
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

use crate::ethernet::EthernetPacket;
use crate::frame::{Frame, ETHERNET_FRAME_SIZE};
use crate::ip6::Ip6Packet;
use crate::pool::{ScopedToken, ScopedTokenList, TokenPool};
use crate::tcp::TcpPacket;
use crate::{FramePool, Interface, MacAddr, MemoryPool, NetworkDevice};

#[derive(PartialEq, Default)]
pub enum TcpState {
    #[default]
    Idle,
    Listening,
    SyncReceived,
    Connected,
    DisconnectingWaitAck,
    DisconectingWaitFin,
}

pub struct Socket<'a, 'b> {
    // Local TCP port
    port: u16,
    // Ip6 address of the remote endpoint.
    remote_mac_addr: MacAddr,
    // Ip6 address of the remote endpoint.
    remote_ip6_address: Ip6Addr,
    // TCP port of the remote endpoint
    remote_tcp_port: u16,
    // Remote window size
    #[allow(unused)]
    remote_tcp_window_size: u16,
    // Remote maximum segment size,
    remote_tcp_maximum_segment_size: u16,
    // The latest acknowledgement number recieved from the remote endpoint.
    remote_ack: u64,
    // The acknowledgement number for the next TCP packet to send.
    ack: u64,
    // Initial sequence number of the TCP session.
    initial_sequence_number: u64,
    // We use this to keep track of #received frames and send ACK on every other packet received.
    num_data_frames_received: u64,
    // The amount of data currently in `data_frames`
    data_size: usize,
    // TCP frames pending for process, sorted according to sequence number.
    tcp_recv_queue: ScopedTokenList<'a, 'b>,
    // Accepted TCP frames that contains data.
    tcp_data_frames: ScopedTokenList<'a, 'b>,
    // State of socket.
    tcp_state: TcpState,
}

impl<'a, 'b> Socket<'a, 'b> {
    /// Creates a new instance.
    pub fn new(port: u16, memory_pool: &'b MemoryPool<'a>) -> Self {
        Self::new_from_token_pool(port, &memory_pool.token_pool)
    }

    fn new_from_token_pool(port: u16, token_pool: &'b TokenPool<'a>) -> Self {
        Self {
            port: port,
            remote_mac_addr: Default::default(),
            remote_ip6_address: Default::default(),
            remote_tcp_port: 0,
            remote_tcp_window_size: 0,
            remote_tcp_maximum_segment_size: 0,
            remote_ack: 0,
            ack: 0,
            initial_sequence_number: 0,
            num_data_frames_received: 0,
            data_size: 0,
            tcp_recv_queue: ScopedTokenList::new(token_pool),
            tcp_data_frames: ScopedTokenList::new(token_pool),
            tcp_state: TcpState::Idle,
        }
    }

    /// Resets the socket.
    pub fn reset(&mut self) {
        *self = Self::new_from_token_pool(self.port, self.tcp_data_frames.pool());
    }

    /// Checks if the socket is connected to a remote.
    pub fn has_remote(&self) -> bool {
        self.tcp_state != TcpState::Idle && self.tcp_state != TcpState::Listening
    }

    /// Checks if the socket is currently Idle.
    pub fn idle(&self) -> bool {
        self.tcp_state == TcpState::Idle
    }

    /// Checks if the socket is in a connected state.
    pub fn can_exchange_data(&self) -> bool {
        self.tcp_state == TcpState::Connected
    }

    /// Enters a listen state. Existing connection will be reset.
    pub fn accept(&mut self) {
        self.reset();
        self.tcp_state = TcpState::Listening;
    }

    /// Gets the remote ip6 address.
    pub fn remote_ip6_addr(&self) -> Option<Ip6Addr> {
        match self.has_remote() {
            true => Some(self.remote_ip6_address),
            _ => None,
        }
    }

    /// Gets the remote endpoint ack number. This reflects the number of bytes confirmed recieved.
    pub(crate) fn remote_ack(&self) -> u64 {
        self.remote_ack
    }

    /// Gets the remote maximum segment size.
    pub(crate) fn remote_mss(&self) -> u16 {
        self.remote_tcp_maximum_segment_size
    }

    /// Reads TCP data from the data frames up to `out.len()`. Returns the actual size read.
    pub(crate) fn receive(&mut self, frame_pool: &mut FramePool, out: &mut [u8]) -> usize {
        let mut read_size = 0usize;
        while read_size < out.len() {
            let Some(token_id) = self.tcp_data_frames.front() else {
                break;
            };
            let (read, remain) =
                frame_pool.rx_frames[token_id].dequeue_tcp_data(&mut out[read_size..]);
            read_size += read;
            if remain == 0 {
                self.tcp_data_frames.pop_front();
            }
        }
        read_size
    }

    /// Sends a TCP data frame.
    pub(crate) fn send(
        &mut self,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
        data: &[u8],
    ) {
        self.send_tcp_data_frame(
            TCP_FLAGS_PUSH | TCP_FLAGS_ACK,
            frame_pool,
            interface,
            net_dev,
            data,
        );
    }

    /// Enters and start closing sequence.
    pub(crate) fn close(
        &mut self,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        match self.tcp_state {
            TcpState::Listening => {
                self.tcp_state = TcpState::Idle;
            }
            TcpState::SyncReceived => {
                self.send_tcp_flag_only_frame(TCP_FLAGS_RST, frame_pool, interface, net_dev);
                self.tcp_state = TcpState::Idle;
            }
            TcpState::Connected => {
                self.send_tcp_flag_only_frame(
                    TCP_FLAGS_FIN | TCP_FLAGS_ACK,
                    frame_pool,
                    interface,
                    net_dev,
                );
                self.tcp_state = TcpState::DisconectingWaitFin;
            }
            _ => {}
        }
    }

    /// Checks and accepts a TCP IP6 frame into the receive queue.
    ///
    /// Returns None if the frame is accepted. Returns the token if not.
    pub(crate) fn take_tcp6_frame(
        &mut self,
        frame_token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) -> Option<ScopedToken<'a, 'b>> {
        match self.check_tcp6_frame(&mut frame_pool.rx_frames[frame_token.id()]) {
            true => {
                self.enqueue_tcp_frame(frame_token, frame_pool.rx_frames);
                let _ = self.state_machine(frame_pool, interface, net_dev);
                None
            }
            false => Some(frame_token),
        }
    }

    /// A helper for checking if a TCP6 frame is for this socket and populates TCP related frame
    /// metadata.
    ///
    /// Returns true if the frame should be enqueued.
    fn check_tcp6_frame(&mut self, frame: &mut Frame) -> bool {
        (|| {
            let (metadata, frame) = frame.unpack_mut()?;
            let ether_packet = EthernetPacket(frame);
            let (_, ip6_packet) = ether_packet.parse_as::<Ip6Packet>()?;
            let (_, tcp_packet) = ip6_packet.parse_as::<TcpPacket>()?;
            let (tcp_hdr, data) = tcp_packet.parse()?;
            // Check if it is for our port.
            if u16::from_be(tcp_hdr.dst_port) != self.port {
                return None;
            }
            metadata.tcp_flags = tcp_hdr.flags;
            if self.has_remote() {
                // Checks if it comes from the remote port.
                if self.remote_tcp_port != u16::from_be(tcp_hdr.src_port) {
                    return None;
                }
                // Computes the extended sequence/ack number
                metadata.tcp_sequence =
                    Self::extended_sequence_number(u32::from_be(tcp_hdr.sequence), self.ack)?;
                metadata.tcp_ack =
                    Self::extended_sequence_number(u32::from_be(tcp_hdr.ack), self.remote_ack)?;
                metadata.tcp_data_offset = (data.as_ptr() as usize) - (frame.as_ptr() as usize);
                metadata.tcp_data_size = data.len();
                metadata.tcp_data_read = 0;
            }
            Some(())
        })()
        .is_some()
    }

    /// TCP sequence number is a 32bit integer and wraps back to start from 0 once it overflows.
    /// This makes it tricky to tell which frame is earlier/older in the case of overflow. This
    /// helper derives the extended 64bit sequence number that recovers possible wrapping. The
    /// derivation is based on the following assumptions:
    ///
    ///   1. We know the 64bit extended sequence number of the latest received TCP frame, denoted
    ///      by `reference`.
    ///   2. The target frame and `reference` is within a single TCP window, which should be no
    ///      larger than 1GB by TCP spec.
    ///
    /// Based on this assumption, suppose our reference's 64 bit extended sequence is
    /// 0x00000004_00000005 and the target's 32bit sequence number is 0x00000003. The target's
    /// 64bits sequence number can only come from the following 3 candidates:
    ///
    ///   1. 0x00000005_00000000 + 0x00000003 (newer frame, wrap forward)
    ///   2. 0x00000004_00000000 + 0x00000003 (no wrapping, maybe newer or older)
    ///   3. 0x00000003_00000000 + 0x00000003 (older frame, wrap backward)
    ///
    /// We simply take the one that has an absolute gap with `reference` no larger than 1GB. If
    /// none of them meets the condition, None is returned and the frame should be considered bogus
    /// and discarded.
    fn extended_sequence_number(value: u32, reference: u64) -> Option<u64> {
        let ref_high_32 = reference & 0xffffffff00000000;
        let candidates = [
            (ref_high_32 + (value as u64)).overflowing_add(1u64 << 32).0,
            ref_high_32 + (value as u64),
            (ref_high_32 + (value as u64)).overflowing_sub(1u64 << 32).0,
        ];
        candidates.iter().find(|v| v.abs_diff(reference) <= (1 << 30)).copied()
    }

    /// A helper to enqueue a TCP frame.
    fn enqueue_tcp_frame(&mut self, frame_token: ScopedToken<'a, 'b>, rx_frames: &[Frame]) {
        match self.tcp_recv_queue.back() {
            // In most cases, the frame should be the newest and pushed at the back.
            Some(last_id)
                if rx_frames[frame_token.id()].metadata.tcp_sequence
                    > rx_frames[last_id].metadata.tcp_sequence =>
            {
                self.tcp_recv_queue.push_back(frame_token);
            }
            _ => {
                // In the case of out-of-order transfer, inserts the frame into its
                // sequence sorted position.
                self.tcp_recv_queue.insert_before(frame_token, |pos, input| {
                    rx_frames[input].metadata.tcp_sequence < rx_frames[pos].metadata.tcp_sequence
                });
            }
        }
    }

    /// Tcp state machine.
    fn state_machine(
        &mut self,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) -> Option<()> {
        loop {
            let frame_token = self.tcp_recv_queue.pop_front()?;
            let frame = &frame_pool.rx_frames[frame_token.id()];
            let (metadata, _) = frame.unpack()?;

            // Check packet loss.
            if self.has_remote() {
                if metadata.tcp_sequence > self.ack {
                    // There's a gap in the sequence number. This indicates some packet is lost.
                    // Put the frame back to the queue, wait for the remote to resend the missing
                    // frames.
                    self.tcp_recv_queue.push_front(frame_token);
                    // Send a ACK frame with selective acknowledgement to tell the remote what
                    // frame(s) are missing.
                    self.send_tcp_sack_frame(frame_pool, interface, net_dev);
                    // self.send_tcp_flag_only_frame(TCP_FLAGS_ACK, frame_pool, interface, net_dev);
                    return None;
                }

                if metadata.tcp_sequence < self.ack || metadata.tcp_ack < self.remote_ack {
                    // This indicates a duplicate re-transmission. It can be caused by us not
                    // sending ack quick enough or our ack is lost again. We simply re-send the ack
                    // in this case.
                    self.send_tcp_flag_only_frame(TCP_FLAGS_ACK, frame_pool, interface, net_dev);
                    return None;
                }
            }
            // Update the remote acknowledgement number.
            self.remote_ack = metadata.tcp_ack;

            // Update state.
            match self.tcp_state {
                TcpState::Idle => {}
                TcpState::Listening => {
                    self.tcp_state_listening_step(frame_token, frame_pool, interface, net_dev);
                }
                TcpState::SyncReceived => {
                    self.tcp_state_sync_received_step(frame);
                }
                TcpState::Connected => {
                    self.tcp_state_sync_connected_step(frame_token, frame_pool, interface, net_dev);
                }
                TcpState::DisconnectingWaitAck => {
                    self.tcp_state_disconnecting_wait_ack_step(frame);
                }
                TcpState::DisconectingWaitFin => {
                    self.tcp_state_disconnecting_wait_fin_step(
                        frame_token,
                        frame_pool,
                        interface,
                        net_dev,
                    );
                }
            };
        }
    }

    /// State machine procedure for `TcpState::Listening`
    fn tcp_state_listening_step(
        &mut self,
        token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        let frame = &frame_pool.rx_frames[token.id()];
        if (frame.metadata.tcp_flags & TCP_FLAGS_SYN) == 0 {
            return;
        }

        let (_, frame) = frame.unpack().unwrap();
        let ether_packet = EthernetPacket(frame);
        let (eth_hdr, ip6_packet) = ether_packet.parse_as::<Ip6Packet>().unwrap();
        let (ip6_hdr, tcp_packet) = ip6_packet.parse_as::<TcpPacket>().unwrap();
        let (tcp_hdr, _) = tcp_packet.parse().unwrap();

        // Populates connection parameters
        self.remote_mac_addr = eth_hdr.src_mac;
        self.remote_ip6_address = ip6_hdr.src_addr;
        self.remote_tcp_port = u16::from_be(tcp_hdr.src_port);
        self.initial_sequence_number = u32::from_be(tcp_hdr.sequence) as u64;
        self.ack = self.initial_sequence_number;
        self.num_data_frames_received = 0;
        self.remote_ack = 0;

        // Parses TCP maximum segment size option
        const TCP_DEFAULT_MSS: u16 = 536; // TCP default maximum segment size.
        self.remote_tcp_maximum_segment_size =
            tcp_packet.maximum_segment_size().unwrap_or(TCP_DEFAULT_MSS);

        // Syn frame count as 1 byte of data. Increment our ack number by 1.
        self.ack += 1;
        // Ack the syn
        self.send_tcp_syn_ack_frame(frame_pool, interface, net_dev);
        self.tcp_state = TcpState::SyncReceived;
    }

    /// State machine procedure for `TcpState::SyncReceived`
    fn tcp_state_sync_received_step(&mut self, frame: &Frame) {
        if (frame.metadata.tcp_flags & TCP_FLAGS_ACK) != 0 {
            self.tcp_state = TcpState::Connected;
        }
    }

    /// State machine procedure for `TcpState::Connected`
    fn tcp_state_sync_connected_step(
        &mut self,
        frame_token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        let metadata = &frame_pool.rx_frames[frame_token.id()].metadata;
        if (metadata.tcp_flags & TCP_FLAGS_FIN) != 0 {
            // Remote requests to disconnec.
            self.ack += 1; // FIN counts as 1 byte of data.
            self.send_tcp_flag_only_frame(
                TCP_FLAGS_FIN | TCP_FLAGS_ACK,
                frame_pool,
                interface,
                net_dev,
            );
            self.tcp_state = TcpState::DisconnectingWaitAck;
        } else if metadata.tcp_data_size != 0 {
            // Regular TCP data frame. Move it to the list of data frames.
            self.tcp_data_frames.push_back(frame_token);
            self.data_size += metadata.tcp_data_size;
            // Data received. Updates our ack number.
            self.ack =
                self.ack.checked_add(u64::try_from(metadata.tcp_data_size).unwrap()).unwrap();
            self.num_data_frames_received += 1;
            if (metadata.tcp_flags & TCP_FLAGS_PUSH) != 0 {
                // Ack on every other data packet.
                self.send_tcp_flag_only_frame(TCP_FLAGS_ACK, frame_pool, interface, net_dev);
            }
        }
    }

    /// State machine procedure for `TcpState::DisconnectingWaitAck`
    fn tcp_state_disconnecting_wait_ack_step(&mut self, frame: &Frame) {
        if (frame.metadata.tcp_flags & TCP_FLAGS_ACK) != 0 {
            self.tcp_state = TcpState::Idle;
        }
    }

    /// State machine procedure for `TcpState::DisconectingWaitFin`
    fn tcp_state_disconnecting_wait_fin_step(
        &mut self,
        frame_token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        let frame = &frame_pool.rx_frames[frame_token.id()];
        if (frame.metadata.tcp_flags & TCP_FLAGS_ACK) != 0 {
            // FIN frame counts as 1 byte of data. Ack needs to increase by 1.
            self.ack += 1;
            self.send_tcp_flag_only_frame(TCP_FLAGS_ACK, frame_pool, interface, net_dev);
            self.tcp_state = TcpState::Idle;
        } else {
            // if we receive other type of messages, assume the remote didn't receive our FIN
            // request and we resend it.
            self.send_tcp_flag_only_frame(
                TCP_FLAGS_FIN | TCP_FLAGS_ACK,
                frame_pool,
                interface,
                net_dev,
            );
        }
    }

    // Following are helper methods for constructing network frames based on the socket's
    // parameters.

    /// Populates an ethernet header.
    fn set_ethernet_header(&self, mac_addr: MacAddr, eth_hdr: &mut EthernetHeader) {
        *eth_hdr = EthernetHeader {
            dest_mac: self.remote_mac_addr,
            src_mac: mac_addr,
            protocol_or_length: u16::to_be(ETHERNET_PROTOCOL_TYPE_IP6),
        };
    }

    /// Populates an Ip6 header.
    fn set_ip6_header(&self, ip6_addr: Ip6Addr, data_size: usize, ip6_hdr: &mut Ip6Header) {
        *ip6_hdr = Ip6Header {
            version_class_flow: 0x00000060,
            payload_length: u16::try_from(data_size).unwrap().to_be(),
            next_header_type: IP_PROTOCOL_TYPE_TCP,
            hop_limit: 0xff,
            src_addr: ip6_addr,
            dst_addr: self.remote_ip6_address,
        };
    }

    /// Populates a TCP header.
    fn set_tcp_header(&self, flags: u8, tcp_hdr: &mut TcpHeader) {
        *tcp_hdr = TcpHeader {
            src_port: self.port.to_be(),
            dst_port: self.remote_tcp_port.to_be(),
            sequence: (self.remote_ack as u32).to_be(),
            ack: (self.ack as u32).to_be(),
            header_length: 0x50, // 5 words = 20 bytes
            flags: flags,
            window: 65535u16.to_be(),
            checksum: 0,
            urgent: 0,
        }
    }

    /// Construct a TCP header for handshake.
    fn set_tcp_header_syn(&self, flags: u8, tcp_header_syn: &mut TcpIp6SynHeader) {
        self.set_tcp_header(flags, &mut tcp_header_syn.tcp_hdr);

        // Allow selective acknowledgement.
        tcp_header_syn.sack_permitted_option.option_type = TCP_OPTION_SACK_PERMITTED;
        tcp_header_syn.sack_permitted_option.option_length = size_of::<TcpOptionHeader>() as u8;

        // Set maximum segment size.
        tcp_header_syn.mss_option.option_type = TCP_OPTION_MSS;
        tcp_header_syn.mss_option.option_length =
            (size_of::<TcpOptionHeader>() + size_of::<u16>()) as u8;
        tcp_header_syn.mss = 1500u16.to_be();

        tcp_header_syn.padding = 0;
        tcp_header_syn.tcp_hdr.header_length = (size_of::<TcpIp6SynHeader>() / 4 << 4) as u8;
    }

    /// Constructs and sends a frame for acknowledging the TCP client handshake.
    fn send_tcp_syn_ack_frame(
        &self,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        let frame = Ref::<_, TcpIp6SynFrame>::new_from_prefix(&mut frame_pool.tx_frame[..])
            .map(|(v, _)| v.into_mut())
            .unwrap();
        self.set_ethernet_header(interface.mac_addr(), &mut frame.eth_hdr);
        self.set_ip6_header(interface.ip6_addr(), size_of::<TcpIp6SynHeader>(), &mut frame.ip6_hdr);
        self.set_tcp_header_syn(TCP_FLAGS_SYN | TCP_FLAGS_ACK, &mut frame.tcp_hdr_syn);
        let total_size = frame.as_bytes_mut().len();
        TcpIp6DataFrame::from(frame_pool.tx_frame).update_checksum();
        net_dev.send_frame(&mut frame_pool.tx_frame[..total_size]);
    }

    /// Constructs and sends a frame containing TCP payload
    fn send_tcp_data_frame(
        &self,
        flags: u8,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
        data: &[u8],
    ) {
        let frame = TcpIp6DataFrame::from(frame_pool.tx_frame);
        self.set_ethernet_header(interface.mac_addr(), &mut frame.headers.eth_hdr);
        self.set_ip6_header(
            interface.ip6_addr(),
            size_of::<TcpHeader>().checked_add(data.len()).unwrap(),
            &mut frame.headers.ip6_hdr,
        );
        self.set_tcp_header(flags, &mut frame.headers.tcp_hdr);
        frame.payload[..data.len()].clone_from_slice(data);
        frame.update_checksum();
        net_dev.send_frame(&mut frame.as_bytes_mut()[..size_of::<TcpIp6BaseHeader>() + data.len()]);
    }

    /// Constructs and sends a flag only TCP frame.
    fn send_tcp_flag_only_frame(
        &self,
        flags: u8,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        self.send_tcp_data_frame(flags, frame_pool, interface, net_dev, &[]);
    }

    fn set_tcp_sack_header(&self, hdr: &mut TcpIp6SackHeader, rx_frames: &mut [Frame]) {
        *hdr = Default::default();
        self.set_tcp_header(TCP_FLAGS_ACK, &mut hdr.tcp_hdr);

        // The goal here is to compute up to 4 contiguous ranges of received frames and fill them
        // into the TCP sack option array.

        // First frame in queue.
        let metadata = &rx_frames[self.tcp_recv_queue.front().unwrap()].metadata;
        let mut curr_right: u64 =
            metadata.tcp_sequence + u64::try_from(metadata.tcp_data_size).unwrap();
        let mut sack_idx = 0;
        hdr.sacks[sack_idx].left = (metadata.tcp_sequence as u32).to_be();
        hdr.sacks[sack_idx].right = (curr_right as u32).to_be();
        let mut option_length = size_of::<TcpOptionHeader>() + size_of::<TcpOptionSack>();
        for token_id in &self.tcp_recv_queue {
            let metadata = &rx_frames[token_id].metadata;
            let this_left = metadata.tcp_sequence;
            let this_right = this_left + u64::try_from(metadata.tcp_data_size).unwrap();

            if curr_right >= this_left {
                // Contiguout w.r.t previous frame.
                // Use max operation in case some of these frames are spurious re-transmission.
                curr_right = core::cmp::max(curr_right, this_right);
                hdr.sacks[sack_idx].right = (curr_right as u32).to_be();
                continue;
            } else if sack_idx + 1 < hdr.sacks.len() {
                // Discontinous. New range.
                sack_idx += 1;
                hdr.sacks[sack_idx].left = (this_left as u32).to_be();
                hdr.sacks[sack_idx].right = (this_right as u32).to_be();
                curr_right = this_right;
                option_length += size_of::<TcpOptionSack>();
            } else {
                break;
            }
        }
        hdr.sack_option.option_type = TCP_OPTION_SACK;
        hdr.sack_option.option_length = option_length.try_into().unwrap();
        hdr.tcp_hdr.header_length = (size_of::<TcpIp6SackHeader>() / 4 << 4) as u8;
        hdr.padding = 0;
    }

    fn send_tcp_sack_frame(
        &self,
        frame_pool: &mut FramePool,
        interface: &Interface,
        net_dev: &mut impl NetworkDevice,
    ) {
        let frame = Ref::<_, TcpIp6SackFrame>::new_from_prefix(&mut frame_pool.tx_frame[..])
            .map(|(v, _)| v.into_mut())
            .unwrap();
        self.set_ethernet_header(interface.mac_addr(), &mut frame.eth_hdr);
        self.set_ip6_header(
            interface.ip6_addr(),
            size_of::<TcpIp6SackHeader>(),
            &mut frame.ip6_hdr,
        );
        self.set_tcp_sack_header(&mut frame.tcp_sack_hdr, frame_pool.rx_frames);
        let total_size = frame.as_bytes_mut().len();
        TcpIp6DataFrame::from(frame_pool.tx_frame).update_checksum();
        net_dev.send_frame(&mut frame_pool.tx_frame[..total_size]);
    }
}

/// TCP header for syn handshake.
/// It contains a TCP option that permits selective acknowledgement and Maximum Segment Size.
#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6SynHeader {
    tcp_hdr: TcpHeader,
    sack_permitted_option: TcpOptionHeader,
    mss_option: TcpOptionHeader,
    mss: u16, // Maximum segment size
    padding: u16,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6SynFrame {
    eth_hdr: EthernetHeader,
    ip6_hdr: Ip6Header,
    tcp_hdr_syn: TcpIp6SynHeader,
}

/// A regular TCP IP6 header for data payload
#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6BaseHeader {
    eth_hdr: EthernetHeader,
    ip6_hdr: Ip6Header,
    tcp_hdr: TcpHeader,
}

/// A regular TCP IP6 frame for data payload
#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6DataFrame {
    headers: TcpIp6BaseHeader,
    payload: [u8; ETHERNET_FRAME_SIZE - size_of::<TcpIp6BaseHeader>()],
}

impl TcpIp6DataFrame {
    fn from(buffer: &mut [u8]) -> &mut TcpIp6DataFrame {
        Ref::<_, TcpIp6DataFrame>::new_from_prefix(buffer).map(|(v, _)| v.into_mut()).unwrap()
    }

    fn update_checksum(&mut self) {
        self.headers.tcp_hdr.checksum = 0;
        self.headers.tcp_hdr.checksum =
            Ip6Packet(&self.as_bytes()[size_of::<EthernetHeader>()..]).checksum().unwrap();
    }
}

/// TCP header with selective acknowledgement option.
/// This header is used when sending ACK during packet loss for re-transmiss
#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6SackHeader {
    tcp_hdr: TcpHeader,
    sack_option: TcpOptionHeader,
    sacks: [TcpOptionSack; 4], // 32 bytes. (TCP header max is 60 bytes)
    padding: u16,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TcpIp6SackFrame {
    eth_hdr: EthernetHeader,
    ip6_hdr: Ip6Header,
    tcp_sack_hdr: TcpIp6SackHeader,
}

#[cfg(test)]
mod test {
    use super::*;
}
