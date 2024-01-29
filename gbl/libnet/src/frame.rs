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

// Round up to be 8-bytes aligned.
pub const ETHERNET_FRAME_SIZE: usize = 1522 + 6;

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
pub(crate) struct Frame {
    pub buffer: [u8; ETHERNET_FRAME_SIZE],
    pub metadata: FrameMetadata,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
pub(crate) struct FrameMetadata {
    pub frame_size: usize,

    // The following cache information for a TCP frame to avoid re-parse.

    // The extended tcp sequence number. See Socket::extended_sequence_number().
    pub tcp_sequence: u64,
    // The extended tcp ack number. See Socket::extended_sequence_number().
    pub tcp_ack: u64,
    // The offset where TCP payload starts.
    pub tcp_data_offset: usize,
    // Total size of TCP data.
    pub tcp_data_size: usize,
    // Number of TCP data bytes that has been read out.
    pub tcp_data_read: usize,
    // TCP flag.
    pub tcp_flags: u8,
}

impl Frame {
    /// Returns a reference to `Frame::metadata` and `Frame::buffer`.
    pub fn unpack(&self) -> Option<(&FrameMetadata, &[u8])> {
        Some((&self.metadata, self.buffer.get(..self.metadata.frame_size)?))
    }

    /// Returns a mutable reference to `Frame::metadata` and `Frame::buffer`.
    pub fn unpack_mut(&mut self) -> Option<(&mut FrameMetadata, &mut [u8])> {
        let size = self.metadata.frame_size;
        Some((&mut self.metadata, self.buffer.get_mut(..size)?))
    }

    /// Reads TCP data from the frame up to `out.len()`. Returns the actual read size and the
    /// left over amount of data.
    pub(crate) fn dequeue_tcp_data(&mut self, out: &mut [u8]) -> (usize, usize) {
        let metadata = &mut self.metadata;
        let data = &self.buffer[metadata.tcp_data_offset..][..metadata.tcp_data_size]
            [metadata.tcp_data_read..];
        let to_read = core::cmp::min(out.len(), data.len());
        out[..to_read].clone_from_slice(&data[..to_read]);
        metadata.tcp_data_read += to_read;
        (to_read, data.len() - to_read)
    }
}
