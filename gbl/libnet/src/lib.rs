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

#![cfg_attr(not(test), no_std)]

use core::cell::RefCell;

pub use net_defs::{Ip6Addr, MacAddr};

mod frame;
use frame::{Frame, ETHERNET_FRAME_SIZE};

mod pool;
use pool::{ScopedToken, ScopedTokenList, TokenPool};
mod ethernet;
use ethernet::{EthernetPacket, EthernetPayload};
mod ip6;
use ip6::{Ip6Packet, Ip6Payload};
mod icmp6;
use icmp6::Icmp6Packet;
mod tcp;
use tcp::TcpPacket;
mod socket;
pub use socket::Socket;

pub enum WithTimeoutResult<R> {
    Result(R),
    ResetTimeout,
    None,
}

pub trait NetworkDevice {
    /// Receive a frame from the device
    fn receive_frame(&mut self, out: &mut [u8]) -> usize;

    /// Sends out a frame.
    fn send_frame(&mut self, frame: &mut [u8]);

    /// Get the current timestamp in milliseconds.
    fn timestamp_ms(&mut self) -> u64;

    /// Get the amount of time eplased since a previous timestamp `base`
    fn time_elpased_ms(&mut self, base: u64) -> u64 {
        // Assumes there can be at most one overflow since `base`.
        match self.timestamp_ms() {
            v if v >= base => v - base,
            v => u64::MAX - (base - v),
        }
    }

    /// Repetitively runs a user provided clousure until timeout or complete condition is met.
    ///
    /// * If `f` returns `WithTimeoutResult::Result(R)`, a `Some(R)` is returned immediately.
    /// * If the method has run `f` for `timeout_ms` and only getting `WithTimeoutResult::None`,
    ///   None is returned.
    /// * If `f` returns `WithTimeoutResult::ResetTimeout`, the timeout is reset.
    fn with_timeout_ms<F, R>(&mut self, timeout_ms: u64, mut f: F) -> Option<R>
    where
        F: FnMut(&mut Self) -> WithTimeoutResult<R>,
    {
        let mut base = self.timestamp_ms();
        while self.time_elpased_ms(base) <= timeout_ms {
            match f(self) {
                WithTimeoutResult::Result(v) => {
                    return Some(v);
                }
                WithTimeoutResult::ResetTimeout => {
                    base = self.timestamp_ms();
                }
                _ => {}
            }
        }
        None
    }
}

/// `FramePool` contains pre-allocated frames for receive and transmit.
struct FramePool<'a> {
    // Pre-allocated `Frame` objects for received frames.
    rx_frames: &'a mut [Frame],
    // Pre-allocated buffer for constructing transmit frames.
    tx_frame: &'a mut [u8],
}

/// MemoryPool manages a pre-allocated TokenPool and frame pool.
pub struct MemoryPool<'a> {
    token_pool: TokenPool<'a>,
    frame_pool: RefCell<FramePool<'a>>,
}

impl<'a> MemoryPool<'a> {
    pub fn new(buffer: &'a mut [u8]) -> Option<Self> {
        let (tx_frame, remains) = buffer.split_at_mut(ETHERNET_FRAME_SIZE);
        let (token_pool, rx_frames, _) = pool::new_token_and_object_pool(remains, None)?;
        let frame_pool = RefCell::new(FramePool { rx_frames, tx_frame });
        Some(Self { token_pool, frame_pool })
    }
}

/// `Interface` processes and dispatches network packet for TCP sockets and provides API to accept
// connection, receive/send TCP data.
pub struct Interface<'a, 'b> {
    memory: &'b MemoryPool<'a>,
    // Raw ethernet frames pending for process.
    recv_queue: ScopedTokenList<'a, 'b>,
    mac_addr: MacAddr,
    ip6_addr: Ip6Addr,
}

impl<'a, 'b> Interface<'a, 'b> {
    pub fn new(memory: &'b MemoryPool<'a>, mac_addr: MacAddr, ip6_addr: Ip6Addr) -> Self {
        Self {
            memory: &memory,
            recv_queue: ScopedTokenList::new(&memory.token_pool),
            mac_addr: mac_addr,
            ip6_addr: ip6_addr,
        }
    }

    /// Top level routine that listens and processes all frames until the receive queue is drained.
    fn poll(
        &mut self,
        frame_pool: &mut FramePool<'a>,
        net_dev: &mut impl NetworkDevice,
        sockets: &mut [Socket<'a, 'b>],
    ) {
        loop {
            self.fetch_raw_frames(frame_pool, net_dev);
            match self.recv_queue.pop_front() {
                None => {
                    return;
                }
                Some(token) => {
                    self.process(token, frame_pool, net_dev, sockets);
                }
            };
        }
    }

    /// Drains all available frames from the network device into the receive queue.
    fn fetch_raw_frames(
        &mut self,
        frame_pool: &mut FramePool<'a>,
        net_dev: &mut impl NetworkDevice,
    ) -> usize {
        let mut received = 0;
        loop {
            match self.recv_queue.pool().allocate() {
                Some(token) => {
                    let frame = &mut frame_pool.rx_frames[token.id()];
                    frame.metadata.frame_size = net_dev.receive_frame(&mut frame.buffer[..]);
                    if frame.metadata.frame_size == 0 {
                        return received;
                    }
                    received += 1;
                    self.recv_queue.push_back(token);
                }
                _ => {
                    return received;
                }
            }
        }
    }

    /// Internal helper for processing an internet frame.
    fn process(
        &mut self,
        mut frame_token: ScopedToken<'a, 'b>,
        frame_pool: &mut FramePool<'a>,
        net_dev: &mut impl NetworkDevice,
        sockets: &mut [Socket<'a, 'b>],
    ) -> Option<()> {
        let ethernet_packet = EthernetPacket(frame_pool.rx_frames[frame_token.id()].unpack()?.1);
        match ethernet_packet.parse() {
            Some((_, EthernetPayload::Ip6(v))) => {
                let dst_addr = v.header()?.dst_addr;
                // Check if the frame is for our ip address.
                if (dst_addr != self.ip6_addr
                    && dst_addr != solicited_node_multicast_addr(self.ip6_addr))
                    || !v.verify_checksum()
                {
                    return None;
                }
                match v.parse()? {
                    (_, Ip6Payload::Icmp6(_)) => {
                        self.handle_icmp6_neighbor_solicitation(frame_token, frame_pool, net_dev)?;
                    }
                    (_, Ip6Payload::Tcp(_)) => {
                        for socket in sockets {
                            let res =
                                socket.take_tcp6_frame(frame_token, frame_pool, self, net_dev);
                            // In case we are iterating a long list, proactively check if there are
                            // new frames coming in.
                            self.fetch_raw_frames(frame_pool, net_dev);
                            frame_token = match res {
                                None => {
                                    return Some(());
                                }
                                Some(token) => token,
                            };
                        }
                    }
                }
            }
            _ => {}
        }
        Some(())
    }

    /// Returns the IP6 address
    pub fn ip6_addr(&self) -> Ip6Addr {
        self.ip6_addr
    }

    /// Returns the MAC address
    pub fn mac_addr(&self) -> MacAddr {
        self.mac_addr
    }

    /// The method set `sockets[idx]` to start listening for incoming TCP connection. Then keeps
    /// polling and dispatching network packets to all sockets in the lists until `sockets[idx]`
    /// has a remote endpoint connected to it and is ready for data exchange, or timeout. If
    /// `sockets[idx]` is currently in a TCP session it'll be reset first.
    ///
    /// Returns true if connected.
    pub fn socket_poll_accpet(
        &mut self,
        idx: usize,
        sockets: &mut [Socket<'a, 'b>],
        net_dev: &mut impl NetworkDevice,
        timeout_ms: u64,
    ) -> bool {
        // Claim the frame pool resource exclusively.
        let mut frame_pool = self.memory.frame_pool.borrow_mut();
        sockets[idx].accept();
        net_dev
            .with_timeout_ms(timeout_ms, |net_dev| {
                self.poll(&mut frame_pool, net_dev, sockets);
                match sockets[idx].can_exchange_data() {
                    true => WithTimeoutResult::Result(()),
                    _ => WithTimeoutResult::None,
                }
            })
            .is_some()
    }

    /// The method keeps polling and dispatching packets to a list of sockets while simultaneously
    /// reading from `sockets[idx]`, until exactly `out.len()` amount of data is read. If
    /// `socket[idx]` is disconnected or no new data is received for `idle_timeout_ms`, the
    /// function returns.
    ///
    /// Returns the actual size read.
    pub fn socket_poll_receive_exact(
        &mut self,
        idx: usize,
        sockets: &mut [Socket<'a, 'b>],
        net_dev: &mut impl NetworkDevice,
        idle_timeout_ms: u64,
        out: &mut [u8],
    ) -> usize {
        // Claim the frame pool resource exclusively.
        let mut frame_pool = self.memory.frame_pool.borrow_mut();
        let mut recv_size = 0usize;
        net_dev.with_timeout_ms(idle_timeout_ms, |net_dev| {
            self.poll(&mut frame_pool, net_dev, sockets);
            let new_data = sockets[idx].receive(&mut frame_pool, &mut out[recv_size..]);
            recv_size += new_data;
            if recv_size == out.len() || !sockets[idx].can_exchange_data() {
                return WithTimeoutResult::Result(());
            } else if new_data > 0 {
                return WithTimeoutResult::ResetTimeout;
            }
            WithTimeoutResult::None
        });
        recv_size
    }

    /// The method keeps polling and dispatching packets to a list of sockets while simultaneously
    /// sending `data` from `sockets[idx]` until all is sent. If `socket[idx]` is disconnected or
    /// no new data is confirmed received by the remote for `idle_timeout_ms`, the function
    /// returns.
    ///
    /// Returns the actual size sent.
    pub fn socket_poll_send_exact(
        &mut self,
        idx: usize,
        sockets: &mut [Socket<'a, 'b>],
        net_dev: &mut impl NetworkDevice,
        idle_timeout_ms: u64,
        data: &[u8],
    ) -> usize {
        // Claim the frame pool resource exclusively.
        let mut frame_pool = self.memory.frame_pool.borrow_mut();
        // Acknowledgement number increases for each byte of data confirmed received by the remote.
        // Store the starting number before sending. The number of bytes confirmed received is then
        // the difference between the current ack number and starting ack number.
        let starting_remote_ack = sockets[idx].remote_ack();
        const INITIAL_RETRANSMISSION_TIMEOUT: u64 = 100;
        let mut curr_retrans_timeout = INITIAL_RETRANSMISSION_TIMEOUT;
        net_dev.with_timeout_ms(idle_timeout_ms, |net_dev| {
            if !sockets[idx].can_exchange_data() {
                // Disconnected
                return WithTimeoutResult::Result(());
            }

            let sent = (sockets[idx].remote_ack() - starting_remote_ack).try_into().unwrap();
            let remain = &data[sent..];
            let to_send = core::cmp::min(remain.len(), sockets[idx].remote_mss() as usize);
            // This may not be optimal for sending large amount data, as we are waiting ACK for
            // each frame. A better practice may be to send as much as the remote allows based on
            // its window size. Then for each ACK received, continue to send even more until window
            // size is filled again. We don't expect to send a lot of data from the device at this
            // point. Revisit this if it becomes a problem.
            sockets[idx].send(&mut frame_pool, self, net_dev, &remain[..to_send]);

            // Wait until we see an updated remote ack number.
            let prev_remote_ack = sockets[idx].remote_ack();
            if net_dev
                .with_timeout_ms(curr_retrans_timeout, |net_dev| {
                    self.poll(&mut frame_pool, net_dev, sockets);
                    match prev_remote_ack < sockets[idx].remote_ack() {
                        true => WithTimeoutResult::Result(()),
                        _ => WithTimeoutResult::None,
                    }
                })
                .is_none()
            {
                // Update timeout according to exponential back off.
                curr_retrans_timeout = 2 * curr_retrans_timeout;
                return WithTimeoutResult::None;
            } else if sockets[idx].remote_ack() - starting_remote_ack
                == data.len().try_into().unwrap()
            {
                // All data confirmed received.
                return WithTimeoutResult::Result(());
            } else {
                // New ack. Some amount of data is confirmed received. Resets the idle timeout and
                // retransmission timeout.
                curr_retrans_timeout = INITIAL_RETRANSMISSION_TIMEOUT;
                return WithTimeoutResult::ResetTimeout;
            }
        });
        (sockets[idx].remote_ack() - starting_remote_ack).try_into().unwrap()
    }

    /// The method keeps polling and dispatching packets to a list of sockets and while
    /// simultaneously disconnecting `sockets[idx]` from the remote until it is in idle state, or
    /// timeout.
    pub fn socket_poll_close(
        &mut self,
        idx: usize,
        sockets: &mut [Socket<'a, 'b>],
        net_dev: &mut impl NetworkDevice,
        timeout_ms: u64,
    ) {
        // Claim the frame pool resource exclusively.
        let mut frame_pool = self.memory.frame_pool.borrow_mut();
        sockets[idx].close(&mut frame_pool, self, net_dev);
        net_dev.with_timeout_ms(timeout_ms, |net_dev| {
            self.poll(&mut frame_pool, net_dev, sockets);
            match sockets[idx].idle() {
                true => WithTimeoutResult::Result(()),
                _ => WithTimeoutResult::None,
            }
        });
        sockets[idx].reset();
    }
}

/// Converts a Ip6 address to its solicited node multicast address. This is the address other remote
/// nodes use to broadcast neighbor solicitation for getting its MAC .
fn solicited_node_multicast_addr(addr: Ip6Addr) -> Ip6Addr {
    let mut res: Ip6Addr = Default::default();
    res.addr.as_mut_slice().fill(0);
    res.addr[0] = 0xff;
    res.addr[1] = 0x02;
    res.addr[11] = 1;
    res.addr[12] = 0xff;
    (&mut res.addr[13..16]).clone_from_slice(&addr.addr[13..16]);
    res
}

#[cfg(test)]
mod test {
    use super::*;
}
