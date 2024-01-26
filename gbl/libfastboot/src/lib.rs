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

//! This library provides APIs for receiving, processing and replying to fastboot commands. To use
//! the library:
//!
//! 1. Provide a transport backend by implementing the `Transport<E>` trait where E is a user-level
//!    custom error. i.e.:
//!
//! ```
//! type MyErrorType = &'static str;
//!
//! struct FastbootTransport {}
//!
//! impl Transport<MyErrorType> for TestTransport {
//!     fn receive_packet(&mut self, out: &mut [u8]) -> Result<usize, MyErrorType> {
//!         todo!();
//!     }
//!
//!     fn send_packet(&mut self, packet: &[u8]) -> Result<(), MyErrorType> {
//!         todo!();
//!     }
//! }
//! ```
//!
//! 2. Provide a fastboot command backend by implementing the `FastbootImplementation<E>` trait.
//!    i.e.
//!
//! ```
//! type MyErrorType = &'static str;
//!
//! struct FastbootCommand {}
//!
//! impl FastbootImplementation<MyErrorType> for FastbootTest {
//!     fn get_var(
//!         &mut self,
//!         var: &str,
//!         args: &[&str],
//!         out: &mut [u8],
//!     ) -> Result<usize, MyErrorType> {
//!         todo!();
//!     }
//!
//!     ...
//! }
//!```
//!
//! 3. Construct a `Fastboot` object with a given download buffer. Pass the transport, command
//!    implementation and call the `run()` method:
//!
//! ```
//! let mut fastboot_impl: FastbootCommand = ...;
//! let mut transport: TestTransport = ...;
//! let download_buffer: &mut [u8] = ...;
//! let mut fastboot = Fastboot::new(&mut download_buffer[..]);
//! let result = fastboot.run(&mut transport, &mut fastboot_impl);
//! ```

#![cfg_attr(not(test), no_std)]

use core::fmt::{Display, Write};

const MAX_PACKET_SIZE: usize = 64;
const OKAY: &'static str = "OKAY";

/// Implementation for Fastboot transport interfaces.
pub trait Transport<E> {
    /// Fetches the next fastboot packet into `out`.
    ///
    /// Returns the actual size of the packet on success.
    fn receive_packet(&mut self, out: &mut [u8]) -> Result<usize, E>;

    /// Sends a fastboot packet.
    ///
    /// The method assumes `packet` is sent or at least copied to queue after it returns, where
    /// the buffer can go out of scope without affecting anything.
    fn send_packet(&mut self, packet: &[u8]) -> Result<(), E>;
}

/// Implementation for Fastboot command backends.
pub trait FastbootImplementation<E> {
    /// Gets the value of a variable specified by name and configuration represented by list of
    /// additional arguments in `args`.
    ///
    /// Variable `max-download-size` is reserved by the library.
    fn get_var(&mut self, var: &str, args: &[&str], out: &mut [u8]) -> Result<usize, E>;

    /// Iterates all combinations of fastboot variable, configurations and values that need to be
    /// included in the response to `fastboot getvar all`.
    ///
    /// # Args
    ///
    ///   * `f`: A closure that takes 3 arguments: 1. variable name, 2. a configuration and 3. the
    ///     corresponding variable value. Implementation should call this for all combinations that
    ///     need to be returned for `fastboot getvar all`.
    fn get_var_all<F>(&mut self, f: F) -> Result<(), E>
    where
        F: FnMut(&str, &[&str], &str) -> Result<(), E>;

    // TODO(b/322540167): Add methods for other commands.
}

/// State of a fastboot.
pub enum FastbootState {
    Command,
    Download,
}

/// `Fastboot` provides methods for receiving/processing/replying fastboot commands from a
/// transport.
pub struct Fastboot<'a> {
    state: FastbootState,
    download_buffer: &'a mut [u8],
    downloaded_size: usize,
    total_download_size: usize,
}

impl<'a> Fastboot<'a> {
    /// Creates an instance with a given download buffer.
    pub fn new(download_buffer: &'a mut [u8]) -> Self {
        Self {
            state: FastbootState::Command,
            download_buffer: download_buffer,
            downloaded_size: 0,
            total_download_size: 0,
        }
    }

    /// Process fastboot command/data from a given transport.
    ///
    /// # Args
    ///
    ///   * `transport`: An implementation of Transport<E>. The custom error type `E` must
    ///     implement trait `Display` so that the custom error can be logged in fastboot error
    ///     response.
    ///   * `fb_impl`: An implementation of `FastbootImplementation<E>`. The custom error type `E`
    ///     should be the same as that for `transport`.
    ///
    /// # Returns
    ///
    ///   The method returns on any errors from calls to `transport` methods.
    pub fn run<E, T, F>(&mut self, transport: &mut T, fb_impl: &mut F) -> Result<(), E>
    where
        E: Display,
        T: Transport<E>,
        F: FastbootImplementation<E>,
    {
        loop {
            match self.state {
                FastbootState::Command => {
                    let mut packet = [0u8; MAX_PACKET_SIZE];
                    let cmd_size = transport.receive_packet(&mut packet[..])?;
                    if cmd_size == 0 {
                        continue;
                    }

                    let cmd = core::str::from_utf8(&packet[..cmd_size]).unwrap();
                    let table = Self::command_table::<E, T, F>();
                    let mut found = false;
                    for entry in table {
                        let (name, func) = entry;
                        // Checks exact match.
                        if cmd.starts_with(name) && cmd[name.len()..].get(..1).unwrap_or(":") == ":"
                        {
                            func(self, cmd, transport, fb_impl)?;
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        let mut res = [0u8; MAX_PACKET_SIZE];
                        transport.send_packet(snprintf!(res, "FAILCommand not found"))?;
                    }
                }
                FastbootState::Download => {
                    match transport
                        .receive_packet(&mut self.download_buffer[self.downloaded_size..])
                    {
                        Ok(size) if size > self.total_download_size - self.downloaded_size => {
                            let mut res = [0u8; MAX_PACKET_SIZE];
                            transport.send_packet(snprintf!(
                                res,
                                "FAILMore data received then expected"
                            ))?;
                            self.total_download_size = 0;
                            self.downloaded_size = 0;
                            self.state = FastbootState::Command;
                        }
                        Ok(size) => {
                            self.downloaded_size = self.downloaded_size.checked_add(size).unwrap();
                            if self.downloaded_size == self.total_download_size {
                                self.state = FastbootState::Command;
                                transport.send_packet(OKAY.as_bytes())?;
                            }
                        }
                        Err(e) => {
                            self.total_download_size = 0;
                            self.downloaded_size = 0;
                            return Err(e);
                        }
                    }
                }
            }
        }
    }

    /// Method for hanlding "fastboot getvar ..."
    fn get_var<E, T, F>(
        &mut self,
        command: &str,
        transport: &mut T,
        fb_impl: &mut F,
    ) -> Result<(), E>
    where
        E: Display,
        T: Transport<E>,
        F: FastbootImplementation<E>,
    {
        let (args, argc) = extract_cmd_args::<{ MAX_PACKET_SIZE / 2 }>(command);

        if args[1] == "all" {
            return self.get_var_all(transport, fb_impl);
        }

        let mut var_out = [0u8; MAX_PACKET_SIZE];
        var_out[..OKAY.len()].clone_from_slice(OKAY.as_bytes());
        match self.get_var_impl(
            args[1],
            args.get(2..argc).unwrap_or(&[]),
            &mut var_out[OKAY.len()..],
            fb_impl,
        ) {
            Ok(size) => transport.send_packet(&var_out[..OKAY.len().checked_add(size).unwrap()]),
            Err(e) => transport.send_packet(snprintf!(var_out, "FAIL{}", e)),
        }
    }

    /// A helper for returnning the value for a fastboot variable and configuration.
    fn get_var_impl<E, F>(
        &mut self,
        var: &str,
        args: &[&str],
        out: &mut [u8],
        fb_impl: &mut F,
    ) -> Result<usize, E>
    where
        E: Display,
        F: FastbootImplementation<E>,
    {
        if var == "max-download-size" {
            return Ok(snprintf!(out, "{:#x}", self.download_buffer.len()).len());
        }
        fb_impl.get_var(var, args, out)
    }

    /// Method for hanlding "fastboot getvar all"
    fn get_var_all<E, T, F>(&mut self, transport: &mut T, fb_impl: &mut F) -> Result<(), E>
    where
        E: Display,
        T: Transport<E>,
        F: FastbootImplementation<E>,
    {
        let mut res = [0u8; MAX_PACKET_SIZE];
        // A closure for constructing a string of format `INFO<var>:<args>: <value>`
        let mut process_var = |name: &str, args: &[&str], val: &str| {
            let mut formatted_bytes = FormattedBytes::new(&mut res);
            write!(formatted_bytes, "INFO{}", name).unwrap();
            args.iter().for_each(|arg| write!(formatted_bytes, ":{}", arg).unwrap());
            write!(formatted_bytes, ": {}", val).unwrap();
            let size = formatted_bytes.size();
            transport.send_packet(&res[..size])
        };

        // Process the built-in "max-download-size" variable.
        let mut max_download_size = [0u8; 32];
        let size =
            self.get_var_impl("max-download-size", &[], &mut max_download_size[..], fb_impl)?;
        let size_str = core::str::from_utf8(&max_download_size[..size]).unwrap();
        process_var("max-download-size", &[], size_str)?;

        match fb_impl.get_var_all(|name, args, val| process_var(name, args, val)) {
            Ok(()) => transport.send_packet(snprintf!(res, "OKAY")),
            Err(e) => transport.send_packet(snprintf!(res, "FAIL{}", e)),
        }
    }

    /// Method for hanlding "fastboot download:...".
    fn download<E, T, F>(&mut self, command: &str, transport: &mut T, _: &mut F) -> Result<(), E>
    where
        E: Display,
        T: Transport<E>,
        F: FastbootImplementation<E>,
    {
        let mut res = [0u8; MAX_PACKET_SIZE];
        let (args, argc) = extract_cmd_args::<2>(command);
        if argc != 2 {
            return transport.send_packet(snprintf!(res, "FAILNot enough argument"));
        }
        let size_str = args[1].strip_prefix("0x").unwrap_or(args[1]);
        let total_download_size = match usize::from_str_radix(size_str, 16) {
            Ok(size) => size,
            Err(e) => {
                return transport.send_packet(snprintf!(
                    res,
                    "FAILInvalid hex string {:?}",
                    e.kind()
                ));
            }
        };

        if total_download_size > self.download_buffer.len() {
            return transport.send_packet(snprintf!(res, "FAILDownload size is too big"));
        } else if total_download_size == 0 {
            return transport.send_packet(snprintf!(res, "FAILZero download size"));
        }

        transport.send_packet(snprintf!(res, "DATA{:#x}", total_download_size))?;
        self.total_download_size = total_download_size;
        self.downloaded_size = 0;
        self.state = FastbootState::Download;
        Ok(())
    }

    /// Gets a mapping from commands to methods.
    fn command_table<E, T, F>(
    ) -> [(&'static str, fn(&mut Self, &str, &mut T, &mut F) -> Result<(), E>); 2]
    where
        E: Display,
        T: Transport<E>,
        F: FastbootImplementation<E>,
    {
        [("getvar", Fastboot::get_var::<E, T, F>), ("download", Fastboot::download::<E, T, F>)]
    }
}

/// A helper data structure for writing formatted string to fixed size bytes array.
#[derive(Debug)]
pub struct FormattedBytes<T: AsMut<[u8]>>(T, usize);

impl<T: AsMut<[u8]>> FormattedBytes<T> {
    /// Create an instance.
    pub fn new(buf: T) -> Self {
        Self(buf, 0)
    }

    /// Get the size of content.
    pub fn size(&self) -> usize {
        self.1
    }
}

impl<T: AsMut<[u8]>> core::fmt::Write for FormattedBytes<T> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let buf = &mut self.0.as_mut()[self.1..];
        // Only write as much as the size of the bytes buffer. Additional write is silently
        // ignored.
        let to_write = core::cmp::min(buf.len(), s.len());
        buf[..to_write].clone_from_slice(s[..to_write].as_bytes());
        self.1 += to_write;
        Ok(())
    }
}

/// A convenient macro that behaves similar to snprintf in C.
#[macro_export]
macro_rules! snprintf {
    ( $arr:expr, $( $x:expr ),* ) => {
        {
            let mut formatted_bytes = FormattedBytes::new(&mut $arr[..]);
            write!(formatted_bytes, $($x,)*).unwrap();
            let size = formatted_bytes.size();
            &mut $arr[..size]
        }
    };
}

/// A helper for extracting arguments from a fastboot command into an array.
///
/// Returns a tuple of array and actual number of arguments.
fn extract_cmd_args<const MAX_ARGS: usize>(cmd: &str) -> ([&str; MAX_ARGS], usize) {
    let mut args: [&str; MAX_ARGS] = [""; MAX_ARGS];
    let mut num = 0usize;
    args.iter_mut().zip(cmd.split(':').by_ref()).for_each(|(dst, src)| {
        *dst = src;
        num += 1;
    });
    (args, num)
}

#[cfg(test)]
mod test {
    use super::*;
    use std::collections::{BTreeMap, VecDeque};
    use std::string::String;

    type TestError = &'static str;

    struct FastbootTest {
        // A mapping from (variable name, argument) to variable value.
        vars: BTreeMap<(String, Vec<String>), String>,
    }

    impl FastbootImplementation<TestError> for FastbootTest {
        fn get_var(
            &mut self,
            var: &str,
            args: &[&str],
            out: &mut [u8],
        ) -> Result<usize, TestError> {
            match self.vars.get(&(var.into(), args.iter().map(|s| String::from(*s)).collect())) {
                Some(v) => {
                    out[..v.len()].clone_from_slice(v.as_bytes());
                    Ok(v.len())
                }
                _ => Err("Not Found"),
            }
        }

        fn get_var_all<F>(&mut self, mut f: F) -> Result<(), TestError>
        where
            F: FnMut(&str, &[&str], &str) -> Result<(), TestError>,
        {
            for ((var, config), value) in &self.vars {
                f(
                    var.as_str(),
                    config.iter().map(|v| v.as_str()).collect::<Vec<&str>>().as_slice(),
                    value.as_str(),
                )?;
            }
            Ok(())
        }
    }

    struct TestTransport {
        in_queue: VecDeque<Vec<u8>>,
        out_queue: VecDeque<Vec<u8>>,
    }

    impl TestTransport {
        fn new() -> Self {
            Self { in_queue: VecDeque::new(), out_queue: VecDeque::new() }
        }

        fn add_input(&mut self, packet: &[u8]) {
            self.in_queue.push_back(packet.into());
        }
    }

    impl Transport<TestError> for TestTransport {
        fn receive_packet(&mut self, out: &mut [u8]) -> Result<usize, TestError> {
            match self.in_queue.pop_front() {
                Some(v) => {
                    out[..v.len()].clone_from_slice(&v[..]);
                    Ok(v.len())
                }
                _ => Err("No more data"),
            }
        }

        fn send_packet(&mut self, packet: &[u8]) -> Result<(), TestError> {
            self.out_queue.push_back(packet.into());
            Ok(())
        }
    }

    #[test]
    fn test_get_non_exist_command() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"non_exist");
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(transport.out_queue, [b"FAILCommand not found"]);
    }

    #[test]
    fn test_get_var_max_download_size() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"getvar:max-download-size");
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(transport.out_queue, [b"OKAY0x400"]);
    }

    #[test]
    fn test_get_var() {
        let mut fastboot_impl = FastbootTest {
            vars: BTreeMap::from([
                (("var_0".into(), [].into()), "val_0".into()),
                (("var_1".into(), ["a".into(), "b".into()].into()), "val_1_a_b".into()),
                (("var_1".into(), ["c".into(), "d".into()].into()), "val_1_c_d".into()),
                (("var_2".into(), ["e".into(), "f".into()].into()), "val_2_e_f".into()),
            ]),
        };

        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"getvar:var_0");
        transport.add_input(b"getvar:var_1:a:b");
        transport.add_input(b"getvar:var_1:c:d");
        transport.add_input(b"getvar:var_1"); // Not Found
        transport.add_input(b"getvar:var_2:e:f");
        transport.add_input(b"getvar:var_3"); // Not Found

        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(
            transport.out_queue,
            VecDeque::<Vec<u8>>::from([
                b"OKAYval_0".into(),
                b"OKAYval_1_a_b".into(),
                b"OKAYval_1_c_d".into(),
                b"FAILNot Found".into(),
                b"OKAYval_2_e_f".into(),
                b"FAILNot Found".into(),
            ])
        );
    }

    #[test]
    fn test_get_var_all() {
        let mut fastboot_impl = FastbootTest {
            vars: BTreeMap::from([
                (("var_0".into(), [].into()), "val_0".into()),
                (("var_1".into(), ["a".into(), "b".into()].into()), "val_1_a_b".into()),
                (("var_1".into(), ["c".into(), "d".into()].into()), "val_1_c_d".into()),
                (("var_2".into(), ["e".into(), "f".into()].into()), "val_2_e_f".into()),
            ]),
        };

        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"getvar:all");

        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(
            transport.out_queue,
            VecDeque::<Vec<u8>>::from([
                b"INFOmax-download-size: 0x400".into(),
                b"INFOvar_0: val_0".into(),
                b"INFOvar_1:a:b: val_1_a_b".into(),
                b"INFOvar_1:c:d: val_1_c_d".into(),
                b"INFOvar_2:e:f: val_2_e_f".into(),
                b"OKAY".into(),
            ])
        );
    }

    #[test]
    fn test_download() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let download_content: Vec<u8> =
            (0..download_buffer.len()).into_iter().map(|v| v as u8).collect();
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        // Splits download into two batches.
        let (first, second) = download_content.as_slice().split_at(download_content.len() / 2);
        transport.add_input(format!("download:{:#x}", download_content.len()).as_bytes());
        transport.add_input(first);
        transport.add_input(second);
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(
            transport.out_queue,
            VecDeque::<Vec<u8>>::from([b"DATA0x400".into(), b"OKAY".into(),])
        );
        assert_eq!(download_buffer, download_content);
    }

    #[test]
    fn test_download_not_enough_args() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"download");
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(transport.out_queue, [b"FAILNot enough argument"]);
    }

    #[test]
    fn test_download_invalid_hex_string() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        transport.add_input(b"download:hhh");
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(transport.out_queue.len(), 1);
        assert!(transport.out_queue[0].starts_with(b"FAILInvalid hex string"));
    }

    #[test]
    fn test_download_invalid_download_size() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let mut transport = TestTransport::new();
        transport.add_input(format!("download:{:#x}", download_buffer.len() + 1).as_bytes());
        transport.add_input(b"download:0");
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(
            transport.out_queue,
            VecDeque::<Vec<u8>>::from([
                b"FAILDownload size is too big".into(),
                b"FAILZero download size".into(),
            ])
        );
    }

    #[test]
    fn test_download_more_than_expected() {
        let mut fastboot_impl = FastbootTest { vars: BTreeMap::new() };
        let mut download_buffer = vec![0u8; 1024];
        let download_content: Vec<u8> =
            (0..download_buffer.len()).into_iter().map(|v| v as u8).collect();
        let mut fastboot = Fastboot::new(&mut download_buffer[..]);
        let mut transport = TestTransport::new();
        // Split download into two batches
        let (first, second) = download_content.as_slice().split_at(download_content.len() / 2);
        transport.add_input(format!("download:{:#x}", download_content.len() - 1).as_bytes());
        transport.add_input(first);
        transport.add_input(second);
        // State should be reset to command state.
        transport.add_input(b"getvar:max-download-size");
        let _ = fastboot.run(&mut transport, &mut fastboot_impl);
        assert_eq!(
            transport.out_queue,
            VecDeque::<Vec<u8>>::from([
                b"DATA0x3ff".into(),
                b"FAILMore data received then expected".into(),
                b"OKAY0x400".into(),
            ])
        );
    }
}
