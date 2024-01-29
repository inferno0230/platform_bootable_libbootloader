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

use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt::Write;
use efi::defs::{
    EfiMacAddr, EFI_EVENT_TYPE_NOTIFY_SIGNAL, EFI_EVENT_TYPE_TIMER, EFI_STATUS_ALREADY_STARTED,
    EFI_TIMER_DELAY_TIMER_PERIODIC, EFI_TPL_CALLBACK,
};
use efi::{EfiEntry, EfiError, EventNotify, EventNotifyImpl, Protocol, SimpleNetworkProtocol};
use fastboot::{Fastboot, FastbootImplementation, FormattedBytes, TcpStream, TransportError};
use smoltcp::iface::{Config, Interface, SocketSet};
use smoltcp::phy;
use smoltcp::phy::{Device, DeviceCapabilities, Medium};
use smoltcp::socket::tcp;
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, IpAddress, IpCidr, Ipv6Address};

use crate::error::{EfiAppError, GblEfiError, Result};
use crate::fastboot::GblEfiFastboot;
use crate::net::{GlobalTimestamp, TIMESTAMP_UPDATE_INTERVAL};
use crate::utils;
use crate::utils::{find_gpt_devices, find_net_device};

pub const ETHERNET_FRAME_SIZE: usize = 1536;

pub struct EfiNetworkDevice<'a> {
    protocol: Protocol<'a, SimpleNetworkProtocol>,
    rx_frame: alloc::boxed::Box<[u8; ETHERNET_FRAME_SIZE]>,
    tx_frames: Vec<[u8; ETHERNET_FRAME_SIZE]>,
    tx_frame_curr: usize,
    efi_entry: &'a EfiEntry,
}

impl<'a> EfiNetworkDevice<'a> {
    /// Creates an new instance. Allocates `extra_tx_frames+1` number of TX frames.
    pub fn new(
        protocol: Protocol<'a, SimpleNetworkProtocol>,
        extra_tx_frames: usize,
        efi_entry: &'a EfiEntry,
    ) -> Self {
        Self {
            protocol: protocol,
            rx_frame: alloc::boxed::Box::new([0u8; ETHERNET_FRAME_SIZE]),
            tx_frames: vec![[0u8; ETHERNET_FRAME_SIZE]; extra_tx_frames + 1],
            tx_frame_curr: 0,
            efi_entry: efi_entry,
        }
    }
}

impl net::NetworkDevice for EfiNetworkDevice<'_> {
    /// Receive a frame from the device
    fn receive_frame(&mut self, out: &mut [u8]) -> usize {
        self.protocol.receive(out).map(|(size, _, _, _, _)| size).unwrap_or(0)
    }

    /// Sends out a frame.
    fn send_frame(&mut self, frame: &mut [u8]) {
        let len = frame.len();
        match self.transmit(smoltcp::time::Instant::from_micros(0)) {
            Some(v) => smoltcp::phy::TxToken::consume(v, frame.len(), |buf: &mut [u8]| {
                buf[..len].clone_from_slice(&frame[..len])
            }),
            _ => {}
        }
    }

    /// Get the current timestamp in milliseconds.
    fn timestamp_ms(&mut self) -> u64 {
        crate::net::timestamp()
    }
}

impl<'a> Device for EfiNetworkDevice<'a> {
    type RxToken<'b> = RxToken<'b> where Self: 'b;
    type TxToken<'b> = TxToken<'a, 'b> where Self: 'b;

    fn capabilities(&self) -> DeviceCapabilities {
        let mut res: DeviceCapabilities = Default::default();
        res.max_transmission_unit = 65535;
        res.medium = Medium::Ethernet;
        res
    }

    fn receive<'c>(
        &'c mut self,
        _timestamp: Instant,
    ) -> Option<(Self::RxToken<'c>, Self::TxToken<'c>)> {
        // Receive the next packet from the device.
        match self.protocol.receive(&mut self.rx_frame[..]).ok()?.0 {
            recv_size if recv_size > 0 => Some((
                RxToken(&mut self.rx_frame[..recv_size]),
                TxToken {
                    protocol: &self.protocol,
                    tx_frames: &mut self.tx_frames[..],
                    curr: &mut self.tx_frame_curr,
                },
            )),
            _ => None,
        }
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        Some(TxToken {
            protocol: &self.protocol,
            tx_frames: &mut self.tx_frames[..],
            curr: &mut self.tx_frame_curr,
        })
    }
}

pub struct RxToken<'a>(&'a mut [u8]);

impl phy::RxToken for RxToken<'_> {
    fn consume<R, F>(mut self, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        f(self.0)
    }
}

pub struct TxToken<'a: 'b, 'b> {
    tx_frames: &'b mut [[u8; ETHERNET_FRAME_SIZE]],
    curr: &'b mut usize,
    protocol: &'b Protocol<'a, SimpleNetworkProtocol>,
}

impl TxToken<'_, '_> {
    /// Checkes whether a pointer comes from one of the frame from Self::tx_frames.
    fn is_ptr_from_tx_frames(&self, ptr: usize) -> bool {
        let size = self.tx_frames.len();
        return ptr >= self.tx_frames.as_ptr() as usize
            && ptr <= self.tx_frames.last().unwrap() as *const _ as usize;
    }
}

impl phy::TxToken for TxToken<'_, '_> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        // Recyle a buffer or take one from `tx_frames`.
        let send_buffer = match self.protocol.get_status() {
            Ok((_, ptr)) if self.is_ptr_from_tx_frames(ptr as usize) => {
                // SAFETY: The transmit buffers recycled here are confirmed to come from
                // `EfiNetworkDeviceInternal::tx_frames`, which are guaranteed to have a size of
                // `ETHERNET_FRAME_SIZE` by definition.
                unsafe { core::slice::from_raw_parts_mut(ptr as *mut u8, ETHERNET_FRAME_SIZE) }
            }
            _ => {
                // Some UEFI firmware has internal network service that also recycle buffers, in
                // which case our buffer may be hijacked and will never be returned from our
                // call. In this case, we simply pick a buffer in a circular manner and send
                // anyway.
                *self.curr = (*self.curr + 1) % self.tx_frames.len();
                &mut self.tx_frames[*self.curr][..]
            }
        };

        let result = f(&mut send_buffer[..len]);
        let _ = self.protocol.transmit(
            0,
            &mut send_buffer[..len],
            Default::default(), // Src mac address don't care
            Default::default(), // Dest mac address don't care
            0,
        );
        return result;
    }
}

/// Derives link local ethernet mac address and ip6 address from `EfiMacAddr`.
fn ll_mac_ip6_addr_from_efi_mac(mac: EfiMacAddr) -> (EthernetAddress, IpAddress) {
    let ll_mac_bytes = &mac.addr[..6];
    let mut ip6_bytes = [0u8; 16];
    ip6_bytes[0] = 0xfe;
    ip6_bytes[1] = 0x80;
    ip6_bytes[8] = ll_mac_bytes[0] ^ 2;
    ip6_bytes[9] = ll_mac_bytes[1];
    ip6_bytes[10] = ll_mac_bytes[2];
    ip6_bytes[11] = 0xff;
    ip6_bytes[12] = 0xfe;
    ip6_bytes[13] = ll_mac_bytes[3];
    ip6_bytes[14] = ll_mac_bytes[4];
    ip6_bytes[15] = ll_mac_bytes[5];

    (
        EthernetAddress::from_bytes(ll_mac_bytes),
        IpAddress::Ipv6(Ipv6Address::from_bytes(&ip6_bytes[..])),
    )
}

struct Timer {
    microsecs: i64,
}

impl Timer {
    fn get(&mut self) -> Instant {
        Instant::from_micros(i64::try_from(crate::net::timestamp() * 1000).unwrap())
    }
}

/// A convenient aggregate of data structures for needed operating a single TCP socket.
pub struct EfiTcpSocket<'a: 'b, 'b> {
    dev: &'b mut EfiNetworkDevice<'a>,
    interface: &'b mut Interface,
    socket_set: &'b mut SocketSet<'b>,
    timer: &'b mut Timer,
    efi_entry: &'b EfiEntry,
}

impl<'a: 'b, 'b> EfiTcpSocket<'a, 'b> {
    /// Listens for TCP connection.
    fn listen(&mut self, port: u16) {
        self.get_socket().abort();
        self.get_socket().listen(port);
        while !self.get_socket().is_active() {
            self.poll();
        }
    }

    /// Gets reference to the socket.
    fn get_socket(&mut self) -> &mut tcp::Socket<'b> {
        let handle = self.socket_set.iter().next().unwrap().0;
        self.socket_set.get_mut::<tcp::Socket>(handle)
    }

    /// Checks whether a socket is closed.
    fn is_closed(&mut self) -> bool {
        return !self.get_socket().is_open() || self.get_socket().state() == tcp::State::CloseWait;
    }

    /// Polls network device.
    fn poll(&mut self) {
        self.interface.poll(self.timer.get(), self.dev, self.socket_set);
    }
}

impl fastboot::TcpStream for EfiTcpSocket<'_, '_> {
    fn read_exact(&mut self, out: &mut [u8]) -> core::result::Result<(), TransportError> {
        let mut recv_size = 0;
        while recv_size < out.len() {
            self.poll();
            if self.is_closed() {
                return Err(TransportError::Others("Peer closed"));
            } else if self.get_socket().can_recv() {
                recv_size += self
                    .get_socket()
                    .recv_slice(&mut out[recv_size..])
                    .map_err(|_| TransportError::Others("faile to received"))?;
            }
        }
        Ok(())
    }

    fn write_exact(&mut self, data: &[u8]) -> core::result::Result<(), TransportError> {
        let mut sent_size = 0;
        while sent_size < data.len() || self.get_socket().send_queue() > 0 {
            self.poll();
            if self.is_closed() {
                return Err(TransportError::Others("Peer closed"));
            } else if self.get_socket().can_send() {
                sent_size += self
                    .get_socket()
                    .send_slice(&data[sent_size..])
                    .map_err(|_| TransportError::Others("faile to received"))?;
            }
        }
        Ok(())
    }
}

pub fn fastboot_tcp(efi_entry: &EfiEntry) -> Result<()> {
    let (snp_dev, snp_dev_path) = find_net_device(&efi_entry)?;
    efi_print!(efi_entry, "snp_dev_path: {}\n", snp_dev_path);
    let snp =
        efi_entry.system_table().boot_services().open_protocol::<SimpleNetworkProtocol>(snp_dev)?;
    efi_print!(efi_entry, "Mac address: {:?}\n", snp.mode()?.current_address);
    // Start the device;
    match snp.start() {
        Err(e) if e.err() != efi::ErrorTypes::EfiStatusError(EFI_STATUS_ALREADY_STARTED) => {
            return Err(e.into());
        }
        _ => {}
    };
    // Initialize
    snp.initialize(0, 0).unwrap();
    snp.reset(true)?;

    let (ll_mac, ll_ip6_addr) = ll_mac_ip6_addr_from_efi_mac(snp.mode()?.current_address);
    efi_print!(efi_entry, "ll_mac: {}, ll_ip6_addr: {}\n", ll_mac, ll_ip6_addr);

    let mut event_notify_impl = GlobalTimestamp {};
    let mut event_notify = EventNotify::new(EFI_TPL_CALLBACK, &mut event_notify_impl);
    let timestamp_event = efi_entry
        .system_table()
        .boot_services()
        .create_event(EFI_EVENT_TYPE_TIMER | EFI_EVENT_TYPE_NOTIFY_SIGNAL, Some(&mut event_notify))
        .unwrap();
    efi_entry
        .system_table()
        .boot_services()
        .set_timer(
            &timestamp_event,
            EFI_TIMER_DELAY_TIMER_PERIODIC,
            TIMESTAMP_UPDATE_INTERVAL * 1000 * 10,
        )
        .unwrap();

    let mut timer = Timer { microsecs: 0 };
    let mut efi_net = EfiNetworkDevice::new(snp, 32, efi_entry);
    let mut iface = Interface::new(Config::new(ll_mac.into()), &mut efi_net, timer.get());
    iface.update_ip_addrs(|ip_addrs| ip_addrs.push(IpCidr::new(ll_ip6_addr, 64)).unwrap());

    let mut tx_buffer = vec![0u8; 64 * 1024];
    let mut rx_buffer = vec![0u8; 64 * 1024];
    let tx_socket_buffer = tcp::SocketBuffer::new(&mut tx_buffer[..]);
    let rx_socket_buffer = tcp::SocketBuffer::new(&mut rx_buffer[..]);
    let socket = tcp::Socket::new(rx_socket_buffer, tx_socket_buffer);

    let mut sockets: [_; 1] = Default::default();
    let mut sockets = SocketSet::new(&mut sockets[..]);
    let _ = sockets.add(socket);

    let mut efi_tcp_socket = EfiTcpSocket {
        dev: &mut efi_net,
        interface: &mut iface,
        socket_set: &mut sockets,
        timer: &mut timer,
        efi_entry: &efi_entry,
    };

    efi_print!(efi_entry, "Initializing download buffer...\n");
    let mut download_buffer = vec![0u8; 512 * 1024 * 1024];

    loop {
        efi_print!(efi_entry, "Listening for connection...\n");
        efi_tcp_socket.listen(5554);
        efi_print!(
            efi_entry,
            "connection from {}\n",
            efi_tcp_socket.get_socket().remote_endpoint().unwrap()
        );

        let mut fastboot = fastboot::Fastboot::new(&mut download_buffer[..]);
        let mut fastboot_impl = GblEfiFastboot {};
        efi_print!(efi_entry, "Starting fastboot...\n");
        match fastboot.run_tcp_session(&mut efi_tcp_socket, &mut fastboot_impl) {
            Ok(()) => {
                efi_print!(efi_entry, "Fastboot TCP session ends OK\n");
            }
            Err(e) => {
                efi_print!(efi_entry, "Fastboot TCP session ends {:?}\n", e);
            }
        }
    }

    Ok(())
}
