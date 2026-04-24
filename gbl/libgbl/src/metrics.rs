// Copyright 2026, The Android Open Source Project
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

//! GBL metrics and time traits.

use crate::partition::RAW_PARTITION_NAME_LEN;
use arrayvec::{ArrayString, ArrayVec};
use liberror::Result;

/// Statically allocated container for GBL metrics data.
#[derive(Debug, Default, Clone)]
pub struct GblMetrics {
    /// Start tick captured at entry.
    pub start_tick: Option<u64>,

    /// AVB verification time in hardware ticks.
    pub avb_ticks: Option<u64>,

    /// Per-partition I/O timings in hardware ticks: (Partition Name, Timing).
    pub io_timings_ticks: ArrayVec<(ArrayString<RAW_PARTITION_NAME_LEN>, u64), 16>,

    /// Feature flag: FIT used.
    pub fit_used: bool,
}

impl GblMetrics {
    /// Creates a new instance of `GblMetrics`.
    pub fn new(start_tick: Option<u64>) -> Self {
        Self { start_tick, ..Default::default() }
    }

    /// Records AVB verification time.
    pub fn add_avb_ticks(&mut self, ticks: u64) {
        self.avb_ticks = Some(self.avb_ticks.unwrap_or(0).saturating_add(ticks));
    }

    /// Records an incremental duration for a specific partition I/O.
    pub fn add_io_timing_ticks(&mut self, name: &str, ticks: u64) {
        let base_name =
            crate::partition::split_partition_suffix(name).map(|(base, _)| base).unwrap_or(name);

        if let Some((_, timing)) =
            self.io_timings_ticks.iter_mut().find(|(part_name, _)| part_name == base_name)
        {
            *timing = timing.saturating_add(ticks);
        } else if let Ok(s) = ArrayString::<RAW_PARTITION_NAME_LEN>::try_from(base_name) {
            let _ = self.io_timings_ticks.try_push((s, ticks));
        }
    }
}

/// Interface for hardware timestamp and tick operations.
pub trait GblTime {
    /// Returns the current hardware tick.
    fn current_tick(&self) -> Result<u64>;

    /// Calculates the elapsed ticks since `start`, handling wrap-around.
    fn elapsed_ticks(&self, start: u64) -> Result<u64>;

    /// Converts a hardware tick delta to microseconds.
    fn ticks_to_us(&self, ticks: u64) -> u64;
}
