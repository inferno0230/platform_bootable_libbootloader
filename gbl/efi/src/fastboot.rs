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

// This EFI application implements a demo for booting Android/Fuchsia from disk. See
// bootable/libbootloader/gbl/README.md for how to run the demo. See comments of
// `android_boot:android_boot_demo()` and `fuchsia_boot:fuchsia_boot_demo()` for
// supported/unsupported features at the moment.

use crate::{
    efi_blocks::{find_block_devices, EfiBlockDeviceIo, EfiMultiBlockDevices},
    error::{EfiAppError, GblEfiError, Result as GblResult},
    net::{with_efi_network, EfiTcpSocket},
};
use alloc::vec::Vec;
use core::{cmp::min, fmt::Write, future::Future, mem::take, ops::DerefMut, result::Result};
use efi::{
    defs::{EFI_STATUS_NOT_READY, EFI_STATUS_NOT_STARTED},
    efi_print, efi_println,
    protocol::{android_boot::AndroidBootProtocol, Protocol},
    EfiEntry,
};
use fastboot::{CommandError, Fastboot, TcpStream, Transport, TransportError};
use gbl_async::{yield_now, YieldCounter};
use gbl_cyclic_executor::CyclicExecutor;
use libgbl::fastboot::{GblFastboot, GblFbBlockDevice, GblFbResource, TasksExecutor};
use spin::{Mutex, MutexGuard};

const DEFAULT_TIMEOUT_MS: u64 = 5_000;
const FASTBOOT_TCP_PORT: u16 = 5554;

struct EfiFastbootTcpTransport<'a, 'b, 'c> {
    last_err: GblResult<()>,
    socket: &'c mut EfiTcpSocket<'a, 'b>,
}

impl<'a, 'b, 'c> EfiFastbootTcpTransport<'a, 'b, 'c> {
    fn new(socket: &'c mut EfiTcpSocket<'a, 'b>) -> Self {
        Self { last_err: Ok(()), socket: socket }
    }
}

impl TcpStream for EfiFastbootTcpTransport<'_, '_, '_> {
    /// Reads to `out` for exactly `out.len()` number bytes from the TCP connection.
    async fn read_exact(&mut self, out: &mut [u8]) -> Result<(), TransportError> {
        self.last_err = self.socket.receive_exact(out, DEFAULT_TIMEOUT_MS).await;
        self.last_err.as_ref().map_err(|_| TransportError::Others("TCP read error"))?;
        Ok(())
    }

    /// Sends exactly `data.len()` number bytes from `data` to the TCP connection.
    async fn write_exact(&mut self, data: &[u8]) -> Result<(), TransportError> {
        self.last_err = self.socket.send_exact(data, DEFAULT_TIMEOUT_MS).await;
        self.last_err.as_ref().map_err(|_| TransportError::Others("TCP write error"))?;
        Ok(())
    }
}

/// `UsbTransport` implements the `fastboot::Transport` trait using USB interfaces from
/// EFI_ANDROID_BOOT_PROTOCOL.
pub struct UsbTransport<'a, 'b> {
    last_err: GblResult<()>,
    max_packet_size: usize,
    protocol: &'b Protocol<'a, AndroidBootProtocol>,
    io_yield_counter: YieldCounter,
    prefetched: (Vec<u8>, usize),
}

impl<'a, 'b> UsbTransport<'a, 'b> {
    fn new(max_packet_size: usize, protocol: &'b Protocol<'a, AndroidBootProtocol>) -> Self {
        Self {
            last_err: Ok(()),
            max_packet_size,
            protocol,
            io_yield_counter: YieldCounter::new(u64::MAX),
            prefetched: (vec![0u8; max_packet_size], 0),
        }
    }

    /// Sets the maximum number of bytes to read or write before a force await.
    pub fn set_io_yield_threshold(&mut self, threshold: u64) {
        self.io_yield_counter = YieldCounter::new(threshold)
    }

    /// Waits for the previous send to complete up to `DEFAULT_TIMEOUT_MS` timeout.
    async fn wait_for_send(&self) -> GblResult<()> {
        let timer = crate::utils::Timeout::new(self.protocol.efi_entry(), DEFAULT_TIMEOUT_MS)?;
        let bs = self.protocol.efi_entry().system_table().boot_services();
        while !timer.check()? {
            match bs.check_event(&self.protocol.wait_for_send_completion()?)? {
                true => return Ok(()),
                _ => yield_now().await,
            }
        }
        Err(EfiAppError::Timeout.into())
    }

    /// Waits until the next packet is received.
    async fn receive_packet(&mut self, out: &mut [u8]) -> Result<usize, TransportError> {
        let mut out_size = 0;
        self.last_err = Ok(());
        loop {
            match self.protocol.fastboot_usb_receive(out, &mut out_size) {
                Ok(()) => {
                    self.io_yield_counter.increment(out_size.try_into().unwrap()).await;
                    return Ok(out_size);
                }
                Err(e) if e.is_efi_err(EFI_STATUS_NOT_READY) => yield_now().await,
                Err(e) => {
                    self.last_err = Err(e.into());
                    return Err(TransportError::Others("USB receive error"));
                }
            }
        }
    }

    /// Waits until a packet is available.
    async fn wait_for_packet(&mut self) -> Result<(), TransportError> {
        let mut packet = take(&mut self.prefetched).0;
        let len = self.receive_packet(&mut packet[..]).await?;
        self.prefetched = (packet, len);
        Ok(())
    }
}

impl Transport for UsbTransport<'_, '_> {
    async fn receive_packet(&mut self, out: &mut [u8]) -> Result<usize, TransportError> {
        match &mut self.prefetched {
            (pkt, len) if *len > 0 => {
                out.get_mut(..*len)
                    .ok_or(TransportError::Others("Buffer too small"))?
                    .clone_from_slice(&pkt[..]);
                *len = 0;
                return Ok(*len);
            }
            _ => self.receive_packet(out).await,
        }
    }

    async fn send_packet(&mut self, packet: &[u8]) -> Result<(), TransportError> {
        self.last_err = async {
            let mut curr = &packet[..];
            while !curr.is_empty() {
                let to_send = min(curr.len(), self.max_packet_size);
                let mut out_size = 0;
                self.protocol.fastboot_usb_send(&curr[..to_send], &mut out_size)?;
                self.io_yield_counter.increment(to_send.try_into().unwrap()).await;
                curr = &curr[to_send..];
                self.wait_for_send().await?;
            }
            Ok(())
        }
        .await;
        Ok(*self.last_err.as_ref().map_err(|_| TransportError::Others("USB send error"))?)
    }
}

/// Initializes the Fastboot USB interface and returns a `UsbTransport`.
fn init_usb<'a, 'b>(
    android_boot_protocol: &Option<&'b Protocol<'a, AndroidBootProtocol>>,
) -> GblResult<UsbTransport<'a, 'b>> {
    let protocol = android_boot_protocol.ok_or(EfiAppError::Unsupported)?;
    match protocol.fastboot_usb_interface_stop() {
        Err(e) if !e.is_efi_err(EFI_STATUS_NOT_STARTED) => return Err(e.into()),
        _ => {}
    };
    Ok(UsbTransport::new(protocol.fastboot_usb_interface_start()?, protocol))
}

/// `EfiFbTaskExecutor` wraps a `CyclicExecutor` and implements `TasksExecutor` trait.
#[derive(Default)]
struct EfiFbTaskExecutor<'a>(CyclicExecutor<'a>);

impl<'a> TasksExecutor<'a> for EfiFbTaskExecutor<'a> {
    fn spawn_task(&self, task: impl Future<Output = ()> + 'a) -> Result<(), CommandError> {
        self.0.spawn_task(task);
        Ok(())
    }
}

/// Waits until a shared resource is obtained succesfully.
async fn lock<T>(resource: &Mutex<T>) -> MutexGuard<'_, T> {
    loop {
        // Always yield first so that repetitive calls to the function guarantees at least one yield in between. Otherwise the first future that locks the mutex may be able to execute forever, i.e.:
        // `loop { lock(..).await }`
        yield_now().await;
        match resource.try_lock() {
            Some(v) => return v,
            _ => {}
        }
    }
}

/// A convenient type alias of `GblFastboot` in the EFI context with all generics filled.
///
/// * `'a`: Life time of the task executor borrowed by `GblFastboot` for disk IOs.
/// * `'b`: Life time of the `GblFbResource` borrowed by `GblFastboot`.
/// * `'c`: Life time of the `EfiBlockDeviceIo` borrowed for `BlockIoAsync` implementation.
/// * `'d`: Life time of the &EfiEntry.
type EfiGblFbImpl<'a, 'b, 'c, 'd> =
    GblFastboot<'a, 'b, EfiFbTaskExecutor<'b>, &'c mut EfiBlockDeviceIo<'d>>;

/// Task routine for Fastboot over USB.
async fn fastboot_usb(
    efi_entry: &EfiEntry,
    shared: &Mutex<(&mut EfiGblFbImpl<'_, '_, '_, '_>, &mut Fastboot)>,
    usb: &mut UsbTransport<'_, '_>,
) {
    usb.set_io_yield_threshold(1024 * 1024); // 1MB
    loop {
        match usb.wait_for_packet().await {
            Err(_) => {
                efi_println!(efi_entry, "Fastboot USB error: {:?}", usb.last_err);
                continue;
            }
            _ => {
                let mut shared = lock(shared).await;
                let (gbl_fb, fastboot) = DerefMut::deref_mut(&mut shared);
                if fastboot.process_next_command(usb, *gbl_fb).await.is_err() {
                    efi_println!(efi_entry, "Fastboot USB error: {:?}", usb.last_err);
                }
            }
        }
    }
}

/// Task routine for Fastboot over TCP.
async fn fastboot_tcp(
    efi_entry: &EfiEntry,
    shared: &Mutex<(&mut EfiGblFbImpl<'_, '_, '_, '_>, &mut Fastboot)>,
    socket: &mut EfiTcpSocket<'_, '_>,
) {
    socket.set_io_yield_threshold(1024 * 1024); // 1MB
    let mut listen_start_timestamp = EfiTcpSocket::timestamp(0);
    loop {
        let mut shared = lock(shared).await;
        let (gbl_fb, fastboot) = DerefMut::deref_mut(&mut shared);

        socket.poll();
        let mut reset_socket = false;
        if socket.check_active() {
            let remote = socket.get_socket().remote_endpoint().unwrap();
            efi_println!(efi_entry, "TCP connection from {}", remote);
            let mut transport = EfiFastbootTcpTransport::new(socket);
            let _ = fastboot.run_tcp_session(&mut transport, *gbl_fb).await;
            match transport.last_err {
                Ok(()) | Err(GblEfiError::EfiAppError(EfiAppError::PeerClosed)) => {}
                Err(e) => {
                    efi_println!(efi_entry, "Fastboot TCP error {:?}", e);
                }
            }
            reset_socket = true;
        } else if EfiTcpSocket::timestamp(listen_start_timestamp) > DEFAULT_TIMEOUT_MS {
            // Reset once in a while in case a remote client disconnects in the middle of
            // TCP handshake and leaves the socket in a half open state.
            reset_socket = true;
        }

        if reset_socket {
            listen_start_timestamp = EfiTcpSocket::timestamp(0);
            if let Err(e) = socket.listen(FASTBOOT_TCP_PORT) {
                efi_println!(efi_entry, "TCP listen error: {:?}", e);
            }
        }
    }
}

/// Run Fastboot over USB and TCP (concurrently) if transports are available.
fn fastboot_loop(
    efi_entry: &EfiEntry,
    gbl_fb: &mut EfiGblFbImpl<'_, '_, '_, '_>,
    fastboot: &mut Fastboot,
    socket: Option<&mut EfiTcpSocket<'_, '_>>,
    usb: Option<&mut UsbTransport<'_, '_>>,
) -> GblResult<()> {
    if socket.is_none() && usb.is_none() {
        return Err(EfiAppError::Unsupported.into());
    }

    efi_println!(efi_entry, "Fastboot USB: {}", usb.as_ref().map_or("No", |_| "Yes"));
    if let Some(socket) = socket.as_ref() {
        efi_println!(efi_entry, "Fastboot TCP: Yes");
        efi_println!(efi_entry, "Device IP addresses:");
        socket.interface().ip_addrs().iter().for_each(|v| {
            efi_println!(efi_entry, "\t{}", v.address());
        });
    } else {
        efi_println!(efi_entry, "Fastboot TCP: No");
    }

    let disk_io_executor = gbl_fb.task_executor();
    let shared = Mutex::new((gbl_fb, fastboot));
    let fb_tasks_executor: EfiFbTaskExecutor = Default::default();

    // Fastboot over USB task.
    match usb {
        Some(v) => fb_tasks_executor.spawn_task(fastboot_usb(efi_entry, &shared, v))?,
        _ => {}
    }
    // Fastboot over TCP task.
    match socket {
        Some(v) => fb_tasks_executor.spawn_task(fastboot_tcp(efi_entry, &shared, v))?,
        _ => {}
    }
    // Task for scheduling disk IO tasks spawned by Fastboot.
    fb_tasks_executor.spawn_task(async {
        loop {
            disk_io_executor.0.poll()
        }
    })?;
    // Run all tasks.
    fb_tasks_executor.0.run();
    Ok(())
}

/// A helper funtion to create a vector of `GblFbBlockDevice` from `EfiMultiBlockDevices`.
fn create_gbl_fb_blks<'a, 'b>(
    devs: &'b mut EfiMultiBlockDevices<'a>,
) -> Vec<GblFbBlockDevice<'b, &'b mut EfiBlockDeviceIo<'a>>> {
    devs.0.iter_mut().map(|v| GblFbBlockDevice::new(v.as_gpt_dev())).collect::<Vec<_>>()
}

/// Runs Fastboot.
pub fn run_fastboot(
    efi_entry: &EfiEntry,
    android_boot_protocol: Option<&Protocol<'_, AndroidBootProtocol>>,
) -> GblResult<()> {
    // TODO(b/328786603): Figure out where to get download buffer size.
    let mut download_buffers = vec![vec![0u8; 512 * 1024 * 1024]; 2];
    let mut gbl_fb_download_buffers =
        download_buffers.iter_mut().map(|v| v.as_mut_slice().into()).collect::<Vec<_>>();
    let mut gpt_devices = find_block_devices(efi_entry)?;
    let mut gbl_fb_devs = create_gbl_fb_blks(&mut gpt_devices);
    let shared_state = GblFbResource::new(&mut gbl_fb_devs[..], &mut gbl_fb_download_buffers[..]);
    let task_executor: EfiFbTaskExecutor = Default::default();
    let mut gbl_fb = GblFastboot::new(&task_executor, &shared_state);
    let mut fastboot = Fastboot::new();

    let mut usb = match init_usb(&android_boot_protocol) {
        Ok(v) => Some(v),
        Err(e) => {
            efi_println!(efi_entry, "Failed to start USB interface. {:?}.", e);
            None
        }
    };

    match with_efi_network(efi_entry, |socket| -> GblResult<()> {
        fastboot_loop(efi_entry, &mut gbl_fb, &mut fastboot, Some(socket), usb.as_mut())
    }) {
        Err(e) => {
            efi_println!(efi_entry, "Failed to start EFI network. {:?}.", e);
            fastboot_loop(efi_entry, &mut gbl_fb, &mut fastboot, None, usb.as_mut())
        }
        v => v?,
    }
}
