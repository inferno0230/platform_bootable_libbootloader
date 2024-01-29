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

use crate::fastboot::GblEfiFastboot;
use core::sync::atomic::{AtomicU64, Ordering};
use efi::defs::{
    EfiEvent, EfiMacAddr, EFI_EVENT_TYPE_NOTIFY_SIGNAL, EFI_EVENT_TYPE_TIMER,
    EFI_STATUS_ALREADY_STARTED, EFI_TIMER_DELAY_TIMER_PERIODIC, EFI_TPL_CALLBACK,
};
use efi::{EfiEntry, EventNotify, EventNotifyImpl, Protocol, SimpleNetworkProtocol};
use fastboot::{TcpStream, TransportError};
use net::{Interface, Ip6Addr, MacAddr, MemoryPool, NetworkDevice, Socket};

use crate::error::Result;
use crate::net_smoltcp::EfiNetworkDevice;
use crate::utils::find_net_device;

// Period in milliseconds for updating the timestamp.
pub const TIMESTAMP_UPDATE_INTERVAL: u64 = 50;

static GLOBAL_TIMESTAMP: AtomicU64 = AtomicU64::new(0);

pub fn timestamp() -> u64 {
    GLOBAL_TIMESTAMP.load(Ordering::Relaxed)
}

pub struct GlobalTimestamp {}

impl EventNotifyImpl for GlobalTimestamp {
    fn cb(&mut self, _: EfiEvent) {
        GLOBAL_TIMESTAMP.fetch_add(TIMESTAMP_UPDATE_INTERVAL, Ordering::Relaxed);
    }
}

/// Derives link local ethernet mac address and ip6 address from `EfiMacAddr`.
fn ll_mac_ip6_addr_from_efi_mac(mac: EfiMacAddr) -> ([u8; 6], [u8; 16]) {
    let ll_mac_bytes: [u8; 6] = (&mac.addr[..6]).try_into().unwrap();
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

    (ll_mac_bytes, ip6_bytes)
}

pub struct MyIp6Addr(Ip6Addr);

impl core::fmt::Display for MyIp6Addr {
    // Required method
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::result::Result<(), core::fmt::Error> {
        for i in 0..7 {
            write!(f, "{:x}:", u16::from_be_bytes(self.0.addr[i * 2..][..2].try_into().unwrap()))?;
        }
        write!(f, "{:x}", u16::from_be_bytes(self.0.addr[14..][..2].try_into().unwrap()))?;
        Ok(())
    }
}

pub struct TcpChannel<'a, 'b, 'c, 'efi> {
    interface: &'c mut Interface<'a, 'b>,
    sockets: &'c mut [Socket<'a, 'b>],
    net_dev: &'c mut EfiNetworkDevice<'efi>,
}

impl TcpChannel<'_, '_, '_, '_> {
    pub fn accept(&mut self, timeout: u64) -> bool {
        self.interface.socket_poll_accpet(0, self.sockets, self.net_dev, timeout)
    }

    pub fn read_exact(&mut self, out: &mut [u8], timeout: u64) -> usize {
        self.interface.socket_poll_receive_exact(0, self.sockets, self.net_dev, timeout, out)
    }

    pub fn write_exact(&mut self, data: &[u8], timeout: u64) -> usize {
        self.interface.socket_poll_send_exact(0, self.sockets, self.net_dev, timeout, data)
    }
}

impl TcpStream for TcpChannel<'_, '_, '_, '_> {
    /// Reads to `out` for exactly `out.len()` number bytes from the TCP connection.
    fn read_exact(&mut self, out: &mut [u8]) -> core::result::Result<(), TransportError> {
        match self.read_exact(out, u64::MAX) {
            v if v == out.len() => Ok(()),
            _ => Err(TransportError::Others("Failed to read enough")),
        }
    }

    /// Sends exactly `data.len()` number bytes from `data` to the TCP connection.
    fn write_exact(&mut self, data: &[u8]) -> core::result::Result<(), TransportError> {
        match self.write_exact(data, u64::MAX) {
            v if v == data.len() => Ok(()),
            _ => Err(TransportError::Others("Failed to write enough")),
        }
    }
}

pub fn fastboot_tcp(efi_entry: &EfiEntry) -> Result<()> {
    let (snp_dev, _) = find_net_device(&efi_entry)?;
    let snp = efi_entry
        .system_table()
        .boot_services()
        .open_protocol_exclusive::<SimpleNetworkProtocol>(snp_dev)
        .unwrap();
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
    let (mac, ip6) = ll_mac_ip6_addr_from_efi_mac(snp.mode()?.current_address);
    let mut efi_net_dev = EfiNetworkDevice::new(snp, 32, efi_entry);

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

    let mut memory_pool_buffer = vec![0u8; 1024 * 1024];
    let mem = MemoryPool::new(&mut memory_pool_buffer[..]).unwrap();
    let mut interface = Interface::new(&mem, MacAddr { addr: mac }, Ip6Addr { addr: ip6 });
    let mut sockets = [Socket::new(5554, &mem)];
    efi_print!(efi_entry, "Ip6Addr: {}\n", MyIp6Addr(Ip6Addr { addr: ip6 }));
    let mut channel = TcpChannel {
        interface: &mut interface,
        sockets: &mut sockets[..],
        net_dev: &mut efi_net_dev,
    };

    efi_print!(efi_entry, "Initializing fastboot download buffer...\n");
    let mut download_buffer = vec![0u8; 512 * 1024 * 1024];
    let mut fastboot = fastboot::Fastboot::new(&mut download_buffer[..]);
    let mut fastboot_impl = GblEfiFastboot {};
    efi_print!(efi_entry, "Starting fastboot...\n");
    loop {
        if channel.accept(u64::MAX) {
            efi_print!(efi_entry, "Incoming connection\n");
        }
        let _ = fastboot.run_tcp_session(&mut channel, &mut fastboot_impl);
    }
}
