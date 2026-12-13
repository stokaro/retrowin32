//! Parsing PE files.
//!
//! Caller must call the functions in the proper sequence to successfully parse;
//! use File::parse() for the simpler interface.

use crate::{IMAGE_DATA_DIRECTORY, IMAGE_NT_HEADERS32, IMAGE_SECTION_HEADER};
use anyhow::bail;
use memory::Extensions;

fn checked_span(buf: &[u8], offset: u32, length: usize, purpose: &str) -> anyhow::Result<()> {
    let start =
        usize::try_from(offset).map_err(|_| anyhow::anyhow!("{purpose} offset is too large"))?;
    let end = start
        .checked_add(length)
        .ok_or_else(|| anyhow::anyhow!("{purpose} range overflows"))?;
    if end > buf.len() {
        bail!(
            "truncated {purpose}: need bytes {start:#x}..{end:#x}, file has {:#x}",
            buf.len()
        );
    }
    Ok(())
}

pub fn dos_header(buf: &[u8]) -> anyhow::Result<u32> {
    let Some(sig) = buf.get(0..2) else {
        bail!("truncated DOS header: file has {} bytes", buf.len());
    };
    if sig != b"MZ" {
        bail!("invalid DOS signature; wanted 'MZ', got {:?}", sig);
    }
    checked_span(buf, 0x3c, std::mem::size_of::<u32>(), "DOS PE offset")?;
    let pe_offset = buf.get_pod::<u32>(0x3c);
    checked_span(
        buf,
        pe_offset,
        std::mem::size_of::<IMAGE_NT_HEADERS32>(),
        "PE header",
    )?;
    Ok(pe_offset)
}

pub fn pe_header(buf: &[u8], ofs: &mut u32) -> anyhow::Result<IMAGE_NT_HEADERS32> {
    checked_span(
        buf,
        *ofs,
        std::mem::size_of::<IMAGE_NT_HEADERS32>(),
        "PE header",
    )?;
    let header = buf.get_pod::<IMAGE_NT_HEADERS32>(*ofs);
    if header.Signature != *b"PE\0\0" {
        bail!(
            "invalid PE signature; wanted 'PE\\0\\0', got {:x?}",
            header.Signature
        );
    }
    let machine_i386 = 0x14c;
    if header.FileHeader.Machine != machine_i386 {
        bail!(
            "bad machine; wanted {machine_i386:x}, got {:x?}",
            header.FileHeader.Machine
        );
    }
    if header.OptionalHeader.Magic != 0x10b {
        bail!(
            "bad optional-header magic; wanted 10b, got {:x}",
            header.OptionalHeader.Magic
        );
    }
    let fixed_optional = std::mem::size_of::<crate::IMAGE_OPTIONAL_HEADER32>();
    if usize::from(header.FileHeader.SizeOfOptionalHeader) < fixed_optional {
        bail!(
            "optional header is {} bytes; need at least {fixed_optional}",
            header.FileHeader.SizeOfOptionalHeader
        );
    }
    *ofs += std::mem::size_of::<IMAGE_NT_HEADERS32>() as u32;

    Ok(header)
}

pub fn data_directory(
    header: &IMAGE_NT_HEADERS32,
    buf: &[u8],
    ofs: &mut u32,
) -> anyhow::Result<Box<[IMAGE_DATA_DIRECTORY]>> {
    let fixed_optional = std::mem::size_of::<crate::IMAGE_OPTIONAL_HEADER32>();
    let optional_tail = usize::from(header.FileHeader.SizeOfOptionalHeader) - fixed_optional;
    let count = usize::try_from(header.OptionalHeader.NumberOfRvaAndSizes)
        .map_err(|_| anyhow::anyhow!("data-directory count is too large"))?;
    let directory_bytes = count
        .checked_mul(std::mem::size_of::<IMAGE_DATA_DIRECTORY>())
        .ok_or_else(|| anyhow::anyhow!("data-directory size overflows"))?;
    if directory_bytes > optional_tail {
        bail!(
            "{} data directories need {directory_bytes} bytes; optional header leaves {optional_tail}",
            header.OptionalHeader.NumberOfRvaAndSizes
        );
    }
    checked_span(buf, *ofs, optional_tail, "optional-header directories")?;
    let data_directory = buf
        .iter_pod::<IMAGE_DATA_DIRECTORY>(*ofs, header.OptionalHeader.NumberOfRvaAndSizes)
        .collect();
    *ofs = ofs
        .checked_add(u32::try_from(optional_tail).expect("u16 optional header fits u32"))
        .ok_or_else(|| anyhow::anyhow!("optional-header offset overflows"))?;
    Ok(data_directory)
}

pub fn sections(
    header: &IMAGE_NT_HEADERS32,
    buf: &[u8],
    ofs: &mut u32,
) -> anyhow::Result<Box<[IMAGE_SECTION_HEADER]>> {
    let count = usize::from(header.FileHeader.NumberOfSections);
    let bytes = count
        .checked_mul(std::mem::size_of::<IMAGE_SECTION_HEADER>())
        .ok_or_else(|| anyhow::anyhow!("section-table size overflows"))?;
    checked_span(buf, *ofs, bytes, "section table")?;
    let sections = buf
        .iter_pod::<IMAGE_SECTION_HEADER>(*ofs, header.FileHeader.NumberOfSections as u32)
        .collect();
    *ofs = ofs
        .checked_add(
            u32::try_from(bytes).map_err(|_| anyhow::anyhow!("section table is too large"))?,
        )
        .ok_or_else(|| anyhow::anyhow!("section-table offset overflows"))?;
    Ok(sections)
}
