// Copyright 2023, The Android Open Source Project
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

#[cfg(test)]
#[path = "../src/fuchsia.rs"]
mod fuchsia;

use fuchsia::*;

use zerocopy::byteorder::network_endian::U32 as NetworkEndianU32;
use zerocopy::AsBytes;

#[test]
fn test_slot_block_defaults() {
    let sb: SlotBlock = Default::default();
    for (slot, token) in std::iter::zip(sb.slots_iter(), ['a', 'b']) {
        assert_eq!(
            slot,
            Slot {
                suffix: token.into(),
                priority: DEFAULT_PRIORITY.into(),
                bootability: Bootability::Retriable(sb.get_max_retries())
            }
        );
    }

    assert_eq!(
        sb.get_boot_target(),
        BootTarget::NormalBoot(Slot {
            suffix: 'b'.into(),
            priority: DEFAULT_PRIORITY.into(),
            bootability: Bootability::Retriable(sb.get_max_retries())
        })
    );

    assert_eq!(sb.get_oneshot_status(), None);
}

#[test]
fn test_suffix() {
    let slot = Slot {
        suffix: 'a'.into(),
        ..Default::default()
    };
    assert_eq!(BootTarget::Recovery(None).suffix(), 'r'.into());
    assert_eq!(BootTarget::Recovery(Some(slot)).suffix(), slot.suffix);
    assert_eq!(BootTarget::NormalBoot(slot).suffix(), slot.suffix);
}

#[test]
fn test_slot_block_parse() {
    let sb: SlotBlock = Default::default();
    assert_eq!(SlotBlock::deserialize(sb.get_data().as_bytes()), Ok(sb));
}

#[test]
fn test_slot_block_parse_buffer_too_small() {
    let buffer: [u8; 0] = Default::default();
    assert_eq!(
        SlotBlock::deserialize::<&[u8]>(&buffer),
        Err(AbrSlotError::BufferTooSmall),
    );
}

#[test]
fn test_slot_block_parse_bad_magic() {
    let mut sb: SlotBlock = Default::default();
    sb.get_mut_data().magic[0] += 1;
    assert_eq!(
        SlotBlock::deserialize(sb.get_data().as_bytes()),
        Err(AbrSlotError::BadMagic)
    );
}

#[test]
fn test_slot_block_parse_bad_version_major() {
    let mut sb: SlotBlock = Default::default();
    sb.get_mut_data().version_major = 15;
    assert_eq!(
        SlotBlock::deserialize(sb.get_data().as_bytes()),
        Err(AbrSlotError::BadVersion)
    );
}

#[test]
fn test_slot_block_parse_bad_crc() {
    let mut sb: SlotBlock = Default::default();
    let bad_crc = sb.get_data().crc32.get() ^ NetworkEndianU32::MAX_VALUE.get();
    sb.get_mut_data().crc32 = bad_crc.into();
    assert_eq!(
        SlotBlock::deserialize(sb.get_data().as_bytes()),
        Err(AbrSlotError::BadCrc)
    );
}

#[test]
fn test_slot_mark_tried() {
    let mut sb: SlotBlock = Default::default();
    let suffix: Suffix = 'b'.into();
    for i in 1..DEFAULT_RETRIES {
        assert_eq!(sb.mark_slot_tried(suffix), Ok(()));
        assert_eq!(
            sb.slots_iter().nth(1).unwrap(),
            Slot {
                suffix,
                priority: DEFAULT_PRIORITY.into(),
                bootability: Bootability::Retriable((DEFAULT_RETRIES - i).into())
            }
        );
    }

    assert_eq!(sb.mark_slot_tried(suffix), Ok(()));
    assert_eq!(
        sb.slots_iter().nth(1).unwrap(),
        Slot {
            suffix,
            priority: DEFAULT_PRIORITY.into(),
            bootability: Bootability::Unbootable(UnbootableReason::NoMoreTries)
        }
    );
}

#[test]
fn test_slot_mark_tried_successful() {
    let mut sb: SlotBlock = Default::default();
    sb.get_mut_data().slot_data[1].successful = 1;
    let slot = Slot {
        suffix: 'b'.into(),
        priority: DEFAULT_PRIORITY.into(),
        bootability: Bootability::Successful,
    };
    assert_eq!(sb.mark_slot_tried(slot.suffix), Ok(()));
    assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(slot));
}

#[test]
fn test_slot_mark_tried_no_such_slot() {
    let mut sb: SlotBlock = Default::default();
    let suffix: Suffix = '$'.into();
    assert_eq!(sb.mark_slot_tried(suffix), Err(Error::NoSuchSlot(suffix)));
}

#[test]
fn test_slot_mark_tried_unbootable() {
    let mut sb: SlotBlock = Default::default();
    let suffix: Suffix = 'b'.into();
    assert_eq!(
        sb.set_slot_unbootable(suffix, UnbootableReason::UserRequested),
        Ok(())
    );
    assert_eq!(sb.mark_slot_tried(suffix), Err(Error::PermissionDenied));
}

macro_rules! set_unbootable_tests {
                ($($name:ident: $value:expr,)*) => {
                    $(
                        #[test]
                        fn $name() {
                            let mut sb: SlotBlock = Default::default();
                            let suffix: Suffix = 'a'.into();
                            assert_eq!(sb.set_slot_unbootable(suffix, $value), Ok(()));
                            assert_eq!(sb.slots_iter()
                                       .find(|s| s.suffix == suffix)
                                       .unwrap()
                                       .bootability,
                                       Bootability::Unbootable($value)
                            );
                        }
                    )*
                }
            }

use UnbootableReason::*;
set_unbootable_tests! {
    test_set_unbootable_no_more_tries: NoMoreTries,
    test_set_unbootable_system_update: SystemUpdate,
    test_set_unbootable_user_requested: UserRequested,
    test_set_unbootable_verification_failure: VerificationFailure,
    test_set_unbootable_unknown: Unknown,
}

#[test]
fn test_no_bootable_slots_boot_recovery() {
    let mut sb: SlotBlock = Default::default();
    let v: Vec<Slot> = sb.slots_iter().collect();
    for slot in v {
        assert_eq!(
            sb.set_slot_unbootable(slot.suffix, UnbootableReason::UserRequested),
            Ok(())
        );
    }
    assert_eq!(sb.get_boot_target(), BootTarget::Recovery(None));
}

#[test]
fn test_set_active_slot() {
    let mut sb: SlotBlock = Default::default();
    let v: Vec<Slot> = sb.slots_iter().collect();

    assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(v[1]));
    for slot in v.iter() {
        assert_eq!(sb.set_active_slot(slot.suffix), Ok(()));
        assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(*slot));
    }
}

#[test]
fn test_set_active_slot_no_such_slot() {
    let mut sb: SlotBlock = Default::default();
    let bad_suffix: Suffix = '$'.into();
    assert_eq!(
        sb.set_active_slot(bad_suffix),
        Err(Error::NoSuchSlot(bad_suffix))
    );
}

#[test]
fn test_get_slot_last_set_active() {
    let mut sb: SlotBlock = Default::default();
    let v: Vec<Slot> = sb.slots_iter().collect();
    assert_eq!(sb.set_active_slot(v[0].suffix), Ok(()));
    assert_eq!(sb.get_slot_last_set_active(), v[0]);
    for slot in v {
        assert_eq!(sb.set_slot_unbootable(slot.suffix, NoMoreTries), Ok(()));
    }

    assert_eq!(
        sb.get_slot_last_set_active(),
        sb.slots_iter().next().unwrap()
    );
}

macro_rules! set_oneshot_tests {
                ($($name:ident: $value:expr,)*) => {
                    $(
                        #[test]
                        fn $name(){
                            let mut sb: SlotBlock = Default::default();
                            assert_eq!(sb.set_oneshot_status($value), Ok(()));
                            assert_eq!(sb.get_oneshot_status(), Some($value));

                            assert_eq!(sb.get_boot_target(),
                                       BootTarget::NormalBoot(
                                           Slot{
                                               suffix: 'b'.into(),
                                               priority: DEFAULT_PRIORITY.into(),
                                               bootability: Bootability::Retriable(sb.get_max_retries()),
                                           },
                                       ));
                        }
                    )*
                }
            }

set_oneshot_tests! {
    test_set_oneshot_bootloader: OneShot::Bootloader,
    test_set_oneshot_recovery: OneShot::Continue(BootTarget::Recovery(None)),
    test_set_oneshot_slot_a: OneShot::Continue(BootTarget::NormalBoot(
        Slot{
            suffix: 'a'.into(),
            priority: DEFAULT_PRIORITY.into(),
            bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
        })),
    test_set_oneshot_slot_b: OneShot::Continue(BootTarget::NormalBoot(
        Slot{
            suffix: 'b'.into(),
            priority: DEFAULT_PRIORITY.into(),
            bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
        })),

}

#[test]
fn test_clear_oneshot_status() {
    let mut sb: SlotBlock = Default::default();
    assert_eq!(sb.set_oneshot_status(OneShot::Bootloader), Ok(()));
    sb.clear_oneshot_status();
    assert_eq!(sb.get_oneshot_status(), None);
}

#[test]
fn test_set_oneshot_no_such_slot() {
    let mut sb: SlotBlock = Default::default();
    let slot = Slot {
        suffix: '$'.into(),
        priority: DEFAULT_PRIORITY.into(),
        bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
    };
    assert_eq!(
        sb.set_oneshot_status(OneShot::Continue(BootTarget::NormalBoot(slot))),
        Err(Error::NoSuchSlot(slot.suffix))
    );
}

#[test]
fn test_set_oneshot_mistaken_recovery_slotted() {
    let mut sb: SlotBlock = Default::default();
    let slot = sb.slots_iter().next().unwrap();
    assert_eq!(
        sb.set_oneshot_status(OneShot::Continue(BootTarget::Recovery(Some(slot)))),
        Err(Error::PermissionDenied)
    );
}
