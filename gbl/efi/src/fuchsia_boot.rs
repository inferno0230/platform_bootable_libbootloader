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

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use crate::utils::efi_to_zbi_mem_range_type;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use crate::utils::get_efi_mem_attr;
use crate::{efi_blocks::find_block_devices, ops::Ops};
use core::fmt::Write;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use efi::EfiMemoryMap;
use efi::{efi_print, efi_println, EfiEntry};
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use efi_types::{
    EfiMemoryAttributesTableHeader, EfiMemoryDescriptor, EFI_MEMORY_ATTRIBUTE_EMA_RUNTIME,
};
use liberror::Error;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use liberror::Error::BufferTooSmall;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use libgbl::IntegrationError::UnificationError;
use libgbl::{
    fuchsia_boot::{zircon_load_verify_abr, zircon_part_name},
    Result,
};
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use safemath::SafeNum;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use zbi::{defs::zbi_mem_range_t, ZbiContainer, ZbiFlags, ZbiType};
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
use zerocopy::{ByteSliceMut, Ref};

/// Check if the disk GPT layout is a Fuchsia device layout.
pub fn is_fuchsia_gpt(efi_entry: &EfiEntry) -> Result<()> {
    let mut gpt_devices = find_block_devices(&efi_entry)?;
    let partitions: [&[&str]; 8] = [
        &["zircon_a"],
        &["zircon_b"],
        &["zircon_r"],
        &["vbmeta_a"],
        &["vbmeta_b"],
        &["vbmeta_r"],
        &["fvm"],
        &["misc", "durable_boot"],
    ];
    if !partitions
        .iter()
        .all(|&partition| partition.iter().any(|v| gpt_devices.find_partition(*v).is_ok()))
    {
        return Err(Error::NotFound.into());
    }

    Ok(())
}

/// Loads, verifies and boots Fuchsia according to A/B/R.
pub fn fuchsia_boot_demo(efi_entry: EfiEntry) -> Result<()> {
    efi_println!(efi_entry, "Try booting as Fuchsia/Zircon");

    // Allocates buffer for load.
    let mut load_buffer = vec![0u8; 128 * 1024 * 1024]; // 128MB
    let (_zbi_items, _kernel, slot) = {
        let mut blks = find_block_devices(&efi_entry)?;
        let partitions = &blks.as_gbl_parts()?;
        let mut ops = Ops { efi_entry: &efi_entry, partitions };
        zircon_load_verify_abr(&mut ops, &mut load_buffer)?
    };
    efi_println!(efi_entry, "Booting from slot: {}", zircon_part_name(Some(slot)));

    #[cfg(target_arch = "aarch64")]
    {
        // Uses the unused buffer for `exit_boot_services` to store output memory map.
        // The map is not used for now. We currently rely on UEFI firmware to pass memory map via
        // an raw zbi blob in device tree. Long term we want to support adding from EFI memory maps
        // if none is provided.
        let item_size = zbi::ZbiContainer::parse(&mut _zbi_items[..])?.container_size()?;
        let (_, remains) = _zbi_items.split_at_mut(item_size);
        let _ = efi::exit_boot_services(efi_entry, remains).unwrap();
        // SAFETY: The kernel has passed libavb verification or device is unlocked, in which case we
        // assume the caller has addressed all safety and security concerns.
        unsafe { boot::aarch64::jump_zircon_el2_or_lower(_kernel, _zbi_items) };
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        let mut zbi_items = zbi::ZbiContainer::parse(&mut _zbi_items[..])?;
        add_memory_items(&efi_entry, &mut zbi_items)?;
        let items_size = zbi_items.container_size()?;
        let (_, remains) = _zbi_items.split_at_mut(items_size);
        // `exit_boot_service` returnes EFI memory map that is used to derive and append MEM_CONFIG
        // items.
        let _ = efi::exit_boot_services(efi_entry, remains).unwrap();
        // SAFETY: The kernel has passed libavb verification or device is unlocked, in which case we
        // assume the caller has addressed all safety and security concerns.
        unsafe { boot::x86::zbi_boot(_kernel, _zbi_items) };
    }

    #[cfg(target_arch = "riscv64")]
    {
        unimplemented!();
    }
}

// TODO(sergii) correct place? part of some class?
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
const PAGE_SIZE: u64 = 4096;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn add_memory_items<B>(efi_entry: &EfiEntry, zbi_items: &mut ZbiContainer<B>) -> Result<()>
where
    B: ByteSliceMut + PartialEq,
{
    const BUFFER_SIZE: usize = 32 * 1024 / 2;
    let mut buf = [0u8; BUFFER_SIZE];
    let efi_mem_map = efi_entry.system_table().boot_services().get_memory_map(&mut buf)?;

    generate_efi_memory_attributes_table_item(efi_entry, &efi_mem_map, zbi_items)?;

    generate_mem_config_item(&efi_mem_map, zbi_items)?;

    Ok(())
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn generate_efi_memory_attributes_table_item<'b, B>(
    efi_entry: &EfiEntry, // TODO no need for this entry
    efi_mem_map: &EfiMemoryMap<'b>,
    zbi_items: &mut ZbiContainer<B>,
) -> Result<()>
where
    B: ByteSliceMut + PartialEq,
{
    let payload = zbi_items.get_next_payload()?;
    let provided_payload_size = payload.len();
    let (mut header, mut tail) =
        Ref::<&mut [u8], EfiMemoryAttributesTableHeader>::new_from_prefix(payload)
            .ok_or(Error::BadBufferSize)?;

    let efi_memory_attribut_table = get_efi_mem_attr(efi_entry).ok_or(Error::InvalidInput)?;

    let mut items_count = 0u32;
    for efi_mem_desc in efi_mem_map.into_iter() {
        if efi_mem_desc.attributes & EFI_MEMORY_ATTRIBUTE_EMA_RUNTIME == 0 {
            continue;
        }

        let mut base = efi_mem_desc.physical_start;
        let mut size: u64 = (SafeNum::from(efi_mem_desc.number_of_pages) * PAGE_SIZE)
            .try_into()
            .map_err(Error::from)?;

        // This EMAT entry is either a sub-region or a full copy of the memory map region, per
        // EFI 2.10 4.6.4: "Additionally, every memory region described by a Descriptor in
        // EFI_MEMORY_ATTRIBUTES_TABLE must be a sub-region of, or equal to, a descriptor in the
        // table produced by GetMemoryMap()."
        //
        // This means that we do not have to consider the case where the EMAT entry only overlaps
        // the end of the memory map entry.
        //
        // EMAT items are ordered by physical address, so once we go past |base| we can quit the
        // loop.
        for emat_item in efi_memory_attribut_table
            .into_iter()
            .skip_while(move |item| item.physical_start < base)
            .take_while(move |item| item.physical_start < base + size)
        {
            if emat_item.physical_start > base {
                // Create a region for [base ... emat_item->PhysicalStart), because that region is not
                // covered by the EMAT.
                // TODO helper function?
                let tail_len = tail.len();
                let mut generated_item: Ref<&mut [u8], EfiMemoryDescriptor>;
                (generated_item, tail) = Ref::new_from_prefix(tail)
                    .ok_or(UnificationError(BufferTooSmall(Some(tail_len))))?;

                generated_item.physical_start = base;
                generated_item.number_of_pages = (emat_item.physical_start - base) / PAGE_SIZE;
                generated_item.virtual_start = 0;
                generated_item.attributes = EFI_MEMORY_ATTRIBUTE_EMA_RUNTIME;
                generated_item.memory_type = emat_item.memory_type;
                items_count += 1;

                // Adjust base and size forward.
                size -= emat_item.physical_start - base;
                base = emat_item.physical_start;
            } else {
                efi_println!(efi_entry, "emat_item.number_of_pages: {}", emat_item.number_of_pages);
                // emat_item.physical_start == base
                // Create a region for [base ... emat_item->NumberOfPages * PAGE_SIZE)
                let tail_len = tail.len();
                let mut generated_item: Ref<&mut [u8], EfiMemoryDescriptor>;
                (generated_item, tail) = Ref::new_from_prefix(tail)
                    .ok_or(UnificationError(BufferTooSmall(Some(tail_len))))?;
                // TODO
                // *generated_item = *emat_item;
                generated_item.physical_start = emat_item.physical_start;
                generated_item.number_of_pages = emat_item.number_of_pages;
                generated_item.virtual_start = emat_item.virtual_start;
                generated_item.attributes = emat_item.attributes;
                generated_item.memory_type = emat_item.memory_type;

                // Adjust base and size forward.
                base += emat_item.number_of_pages * PAGE_SIZE;
                size -= emat_item.number_of_pages * PAGE_SIZE;
                items_count += 1;
            }
        }

        if size != 0 {
            let tail_len = tail.len();
            let mut generated_item: Ref<&mut [u8], EfiMemoryDescriptor>;
            (generated_item, tail) = Ref::new_from_prefix(tail)
                .ok_or(UnificationError(BufferTooSmall(Some(tail_len))))?;

            generated_item.physical_start = base;
            generated_item.number_of_pages = size / PAGE_SIZE;
            generated_item.virtual_start = 0;
            generated_item.attributes = EFI_MEMORY_ATTRIBUTE_EMA_RUNTIME;
            generated_item.memory_type = efi_mem_desc.memory_type;
            items_count += 1;
        }
    }

    let used_payload = provided_payload_size - tail.len();
    header.descriptor_size = size_of::<EfiMemoryDescriptor>().try_into().map_err(Error::from)?;
    header.number_of_entries = items_count;
    header.reserved = 0;
    header.version = 1;
    efi_println!(efi_entry, "MEM_CONFIG header: {:?}", header);
    zbi_items.create_entry(
        ZbiType::EfiMemoryAttributesTable,
        0,
        ZbiFlags::default(),
        used_payload,
    )?;

    Ok(())
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn generate_mem_config_item<'b, B>(
    efi_mem_map: &EfiMemoryMap<'b>,
    zbi_items: &mut ZbiContainer<B>,
) -> Result<()>
where
    B: ByteSliceMut + PartialEq,
{
    let mut tail = zbi_items.get_next_payload()?;
    let provided_payload_size = tail.len();

    for efi_desc in efi_mem_map.into_iter() {
        let tail_len = tail.len();
        let mut zbi_mem_range: Ref<&mut [u8], zbi_mem_range_t>;
        (zbi_mem_range, tail) =
            Ref::new_from_prefix(tail).ok_or(UnificationError(BufferTooSmall(Some(tail_len))))?;
        zbi_mem_range.paddr = efi_desc.physical_start;
        zbi_mem_range.length = efi_desc.number_of_pages * PAGE_SIZE;
        zbi_mem_range.type_ = efi_to_zbi_mem_range_type(efi_desc.memory_type);
    }

    let used_payload = provided_payload_size - tail.len();
    zbi_items.create_entry(ZbiType::MemConfig, 0, ZbiFlags::default(), used_payload)?;

    Ok(())
}
