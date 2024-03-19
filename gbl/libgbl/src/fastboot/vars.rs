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

use crate::fastboot::{hex_str_to_u64, next_arg, GblFastboot};
use core::fmt::Write;
use core::str::{from_utf8, Split};
use fastboot::{snprintf, CommandError, FormattedBytes};
use gbl_storage::{AsBlockDevice, AsMultiBlockDevices, GPT_NAME_LEN_U16};

/// Internal trait that provides methods for getting fastboot variable values.
pub(crate) trait Variable {
    fn name(&self) -> &'static str;

    /// Get the variable value given arguments.
    fn get(
        &self,
        gbl_fb: &mut GblFastboot,
        args: Split<char>,
        out: &mut [u8],
    ) -> Result<usize, CommandError>;

    /// Iterates and calls `f` on all values/arguments combinations.
    fn get_all(
        &self,
        gbl_fb: &mut GblFastboot,
        f: &mut dyn FnMut(&[&str], &str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError>;
}

// Constant fastboot variable
impl Variable for (&'static str, &'static str) {
    fn name(&self) -> &'static str {
        self.0
    }

    fn get(
        &self,
        _: &mut GblFastboot,
        _: Split<char>,
        out: &mut [u8],
    ) -> Result<usize, CommandError> {
        Ok(snprintf!(out, "{}", self.1).len())
    }

    fn get_all(
        &self,
        _: &mut GblFastboot,
        f: &mut dyn FnMut(&[&str], &str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        f(&[], self.1)
    }
}

/// `Partition` variable provides information of GPT partitions
///
/// `fastboot getvar partition:size:<partition name>[:<block-device>]`
/// `fastboot getvar partition:type:<partition name>[:<block-device>]`
pub(crate) struct Partition {}

impl Variable for Partition {
    fn name(&self) -> &'static str {
        "partition"
    }

    fn get(
        &self,
        gbl_fb: &mut GblFastboot,
        mut args: Split<char>,
        out: &mut [u8],
    ) -> Result<usize, CommandError> {
        let val_type = next_arg(&mut args, "Missing value type")?;
        let part = next_arg(&mut args, "Missing partition name")?;
        let blk_id = args.next().map(|v| hex_str_to_u64(v)).transpose()?;
        match val_type {
            "size" => {
                let sz = match blk_id {
                    Some(id) => gbl_fb.storage().get(id)?.partition_size(part)?,
                    _ => gbl_fb.storage().partition_size(part)?,
                };
                Ok(snprintf!(out, "{:#x}", sz).len())
            }
            "type" => Ok(snprintf!(out, "raw").len()), // Image type not supported yet.
            _ => return Err("Invalid type".into()),
        }
    }

    fn get_all(
        &self,
        gbl_fb: &mut GblFastboot,
        f: &mut dyn FnMut(&[&str], &str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let mut res: Result<(), CommandError> = Ok(());
        let part_name = &mut [0u8; GPT_NAME_LEN_U16 * 2][..];
        let mut size_str = [0u8; 32];
        gbl_fb.storage().for_each_until(&mut |mut v, id| {
            // AsBlockDevice::partition_iter() has `Self:Sized` constraint thus we make it into a
            // &mut &mut dyn AsBlockDevice to meet the bound requirement.
            let v = &mut v;
            let mut id_str = [0u8; 32];
            let id = snprintf!(id_str, "{:x}", id);
            res = (|| {
                let block_size = v.block_size()?;
                for ptn in v.partition_iter() {
                    let sz = ptn
                        .blocks()?
                        .checked_mul(block_size)
                        .ok_or::<CommandError>("Partition size overflow".into())?;
                    let part = ptn.name_to_str(part_name)?;
                    f(&["size", part, id], snprintf!(size_str, "{:#x}", sz))?;
                    // Image type not supported yet.
                    f(&["type", part, id], snprintf!(size_str, "raw"))?;
                }
                Ok(())
            })();
            res.is_err()
        });
        res
    }
}

/// `BlockDevice` variable provides information of block devices.
///
/// `fastboot getvar block-device:<id>:total-blocks`
/// `fastboot getvar block-device:<id>:block-size`
pub(crate) struct BlockDevice {}

impl Variable for BlockDevice {
    fn name(&self) -> &'static str {
        "block-device"
    }

    fn get(
        &self,
        gbl_fb: &mut GblFastboot,
        mut args: Split<char>,
        out: &mut [u8],
    ) -> Result<usize, CommandError> {
        let id = next_arg(&mut args, "Missing block device ID")?;
        let val_type = next_arg(&mut args, "Missing value type")?;
        let id = hex_str_to_u64(id)?;
        let val = match val_type {
            "total-blocks" => gbl_fb.storage().get(id)?.num_blocks()?,
            "block-size" => gbl_fb.storage().get(id)?.block_size()?,
            _ => return Err("Invalid type".into()),
        };
        Ok(snprintf!(out, "{:#x}", val).len())
    }

    fn get_all(
        &self,
        gbl_fb: &mut GblFastboot,
        f: &mut dyn FnMut(&[&str], &str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let mut val = [0u8; 32];
        let mut res: Result<(), CommandError> = Ok(());
        gbl_fb.storage().for_each_until(&mut |blk, id| {
            let mut id_str = [0u8; 32];
            let id = snprintf!(id_str, "{:x}", id);
            res = (|| {
                f(&[id, "total-blocks"], snprintf!(val, "{:#x}", blk.num_blocks()?))?;
                f(&[id, "block-size"], snprintf!(val, "{:#x}", blk.block_size()?))
            })();
            res.is_err()
        });
        res
    }
}
