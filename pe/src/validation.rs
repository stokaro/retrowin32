use anyhow::{bail, ensure};

use crate::{File, IMAGE_DATA_DIRECTORY, IMAGE_DIRECTORY_ENTRY};

const PAGE_SIZE: u32 = 0x1000;
const IMPORT_DESCRIPTOR_SIZE: usize = 20;

/// Validates the PE32 ranges that the interpreter's loader dereferences.
///
/// The loader historically assumed that section, import, and relocation
/// records were already trusted. External modules are not trusted, so callers
/// must run this check before mapping one into guest memory.
pub fn validate_image_for_loading(file: &File, bytes: &[u8]) -> anyhow::Result<()> {
    let view = ImageView { file, bytes };
    view.validate_sections()?;
    if let Some(directory) = file.get_data_directory(IMAGE_DIRECTORY_ENTRY::IMPORT) {
        view.validate_imports(directory)?;
    }
    if let Some(directory) = file.get_data_directory(IMAGE_DIRECTORY_ENTRY::BASERELOC) {
        view.validate_relocations(directory)?;
    }
    Ok(())
}

struct ImageView<'a> {
    file: &'a File,
    bytes: &'a [u8],
}

impl ImageView<'_> {
    fn validate_sections(&self) -> anyhow::Result<()> {
        let image_size = self.file.opt_header.SizeOfImage;
        ensure!(image_size > 0, "image size is zero");
        let headers = self.file.opt_header.SizeOfHeaders;
        ensure!(headers <= image_size, "headers exceed the image size");
        // The declared header allocation can extend past EOF. The loader
        // maps only available file bytes, and File::parse has already checked
        // that the actual header records are present.

        let header_mapping =
            u32::try_from(self.bytes.len().min(PAGE_SIZE as usize)).expect("one page fits in u32");
        let mut mappings = Vec::with_capacity(self.file.sections.len() + 1);
        if header_mapping > 0 {
            mappings.push((0, round_to_page(header_mapping)?, "file headers"));
        }

        for section in &self.file.sections {
            section.characteristics()?;
            let raw_start = if section.PointerToRawData == 1 {
                0
            } else {
                section.PointerToRawData
            };
            let raw_end = raw_start
                .checked_add(section.SizeOfRawData)
                .ok_or_else(|| anyhow::anyhow!("section raw range overflows"))?;
            ensure!(
                usize::try_from(raw_end).is_ok_and(|end| end <= self.bytes.len()),
                "section raw range exceeds the file size"
            );

            let mapped_size = section.VirtualSize.max(section.SizeOfRawData);
            let mapped_end = section
                .VirtualAddress
                .checked_add(mapped_size)
                .ok_or_else(|| anyhow::anyhow!("section image range overflows"))?;
            ensure!(mapped_end <= image_size, "section exceeds the image size");
            if mapped_size > 0 {
                mappings.push((
                    section.VirtualAddress,
                    section
                        .VirtualAddress
                        .checked_add(round_to_page(mapped_size)?)
                        .ok_or_else(|| anyhow::anyhow!("section mapping range overflows"))?,
                    "section",
                ));
            }
        }

        mappings.sort_unstable_by_key(|mapping| mapping.0);
        for pair in mappings.windows(2) {
            let previous = pair[0];
            let next = pair[1];
            ensure!(
                previous.1 <= next.0,
                "{} mapping overlaps {} mapping",
                previous.2,
                next.2
            );
        }

        let entry = self.file.opt_header.AddressOfEntryPoint;
        if entry != 0 {
            ensure!(
                self.is_mapped(entry, 1),
                "entry point is outside the mapped image"
            );
        }
        Ok(())
    }

    fn validate_imports(&self, directory: &IMAGE_DATA_DIRECTORY) -> anyhow::Result<()> {
        let table =
            self.file_bytes(directory.VirtualAddress, directory.Size, "import directory")?;
        let mut offset = 0usize;
        loop {
            let Some(descriptor) = table.get(offset..offset + IMPORT_DESCRIPTOR_SIZE) else {
                bail!("import directory has no terminating descriptor");
            };
            let original_first_thunk = read_u32(descriptor, 0);
            let name = read_u32(descriptor, 12);
            let first_thunk = read_u32(descriptor, 16);
            if name == 0 {
                return Ok(());
            }
            self.c_string(name, "import DLL name")?;

            let lookup = if original_first_thunk == 0 {
                first_thunk
            } else {
                original_first_thunk
            };
            ensure!(lookup != 0, "import descriptor has no lookup table");
            self.validate_thunks(lookup, first_thunk)?;
            offset = offset
                .checked_add(IMPORT_DESCRIPTOR_SIZE)
                .ok_or_else(|| anyhow::anyhow!("import descriptor offset overflows"))?;
        }
    }

    fn validate_thunks(&self, lookup: u32, first_thunk: u32) -> anyhow::Result<()> {
        let max_entries = self.file.opt_header.SizeOfImage / 4;
        for index in 0..max_entries {
            let delta = index
                .checked_mul(4)
                .ok_or_else(|| anyhow::anyhow!("import table offset overflows"))?;
            let lookup_rva = lookup
                .checked_add(delta)
                .ok_or_else(|| anyhow::anyhow!("import lookup range overflows"))?;
            let entry = self.read_u32_rva(lookup_rva, "import lookup entry")?;
            if entry == 0 {
                return Ok(());
            }
            let iat_rva = first_thunk
                .checked_add(delta)
                .ok_or_else(|| anyhow::anyhow!("import address table range overflows"))?;
            ensure!(
                self.is_mapped(iat_rva, 4),
                "import address entry is outside the mapped image"
            );
            if entry & (1 << 31) == 0 {
                let name = entry
                    .checked_add(2)
                    .ok_or_else(|| anyhow::anyhow!("import symbol name range overflows"))?;
                self.c_string(name, "import symbol name")?;
            }
        }
        bail!("import lookup table has no terminator")
    }

    fn validate_relocations(&self, directory: &IMAGE_DATA_DIRECTORY) -> anyhow::Result<()> {
        let table = self.file_bytes(
            directory.VirtualAddress,
            directory.Size,
            "base relocation directory",
        )?;
        let mut offset = 0usize;
        while offset < table.len() {
            let Some(header) = table.get(offset..offset + 8) else {
                bail!("truncated base relocation block header");
            };
            let page = read_u32(header, 0);
            let size = usize::try_from(read_u32(header, 4))
                .map_err(|_| anyhow::anyhow!("base relocation block is too large"))?;
            if page == 0 {
                if size == 0 {
                    ensure!(
                        table[offset..].iter().all(|byte| *byte == 0),
                        "zero relocation sentinel has nonzero trailing data"
                    );
                } else {
                    ensure!(
                        size == 8,
                        "base relocation sentinel has size {size}, expected 8"
                    );
                }
                return Ok(());
            }
            ensure!(
                size >= 8,
                "base relocation block is smaller than its header"
            );
            ensure!(size % 2 == 0, "base relocation block has an odd size");
            let end = offset
                .checked_add(size)
                .ok_or_else(|| anyhow::anyhow!("base relocation block range overflows"))?;
            ensure!(
                end <= table.len(),
                "base relocation block exceeds its directory"
            );
            for entry in table[offset + 8..end].chunks_exact(2) {
                let entry = u16::from_le_bytes([entry[0], entry[1]]);
                let kind = entry >> 12;
                if kind == 0 {
                    continue;
                }
                ensure!(kind == 3, "unsupported base relocation type {kind}");
                let target = page
                    .checked_add(u32::from(entry & 0x0fff))
                    .ok_or_else(|| anyhow::anyhow!("base relocation target overflows"))?;
                ensure!(
                    self.is_mapped(target, 4),
                    "base relocation target is outside the mapped image"
                );
            }
            offset = end;
        }
        Ok(())
    }

    fn read_u32_rva(&self, rva: u32, purpose: &str) -> anyhow::Result<u32> {
        let bytes = self.file_bytes(rva, 4, purpose)?;
        Ok(read_u32(bytes, 0))
    }

    fn c_string(&self, rva: u32, purpose: &str) -> anyhow::Result<&[u8]> {
        let available = self.contiguous_file_bytes(rva, purpose)?;
        let Some(end) = available.iter().position(|byte| *byte == 0) else {
            bail!("{purpose} has no terminator");
        };
        let value = &available[..end];
        ensure!(value.is_ascii(), "{purpose} is not ASCII");
        Ok(value)
    }

    fn file_bytes(&self, rva: u32, size: u32, purpose: &str) -> anyhow::Result<&[u8]> {
        let available = self.contiguous_file_bytes(rva, purpose)?;
        let size = usize::try_from(size).map_err(|_| anyhow::anyhow!("{purpose} is too large"))?;
        available
            .get(..size)
            .ok_or_else(|| anyhow::anyhow!("{purpose} exceeds file-backed image data"))
    }

    fn contiguous_file_bytes(&self, rva: u32, purpose: &str) -> anyhow::Result<&[u8]> {
        ensure!(
            rva < self.file.opt_header.SizeOfImage,
            "{purpose} starts outside the image"
        );
        if rva < self.file.opt_header.SizeOfHeaders {
            let start = usize::try_from(rva)
                .map_err(|_| anyhow::anyhow!("{purpose} offset is too large"))?;
            let end = usize::try_from(self.file.opt_header.SizeOfHeaders)
                .map_err(|_| anyhow::anyhow!("header size is too large"))?
                .min(self.bytes.len());
            return self
                .bytes
                .get(start..end)
                .ok_or_else(|| anyhow::anyhow!("{purpose} is outside file-backed headers"));
        }
        for section in &self.file.sections {
            let Some(delta) = rva.checked_sub(section.VirtualAddress) else {
                continue;
            };
            if delta >= section.SizeOfRawData {
                continue;
            }
            let raw_start = if section.PointerToRawData == 1 {
                0
            } else {
                section.PointerToRawData
            };
            let start = raw_start
                .checked_add(delta)
                .ok_or_else(|| anyhow::anyhow!("{purpose} file offset overflows"))?;
            let end = raw_start
                .checked_add(section.SizeOfRawData)
                .ok_or_else(|| anyhow::anyhow!("{purpose} file range overflows"))?;
            let start = usize::try_from(start)
                .map_err(|_| anyhow::anyhow!("{purpose} offset is too large"))?;
            let end = usize::try_from(end)
                .map_err(|_| anyhow::anyhow!("{purpose} range is too large"))?;
            return self
                .bytes
                .get(start..end)
                .ok_or_else(|| anyhow::anyhow!("{purpose} exceeds the file size"));
        }
        bail!("{purpose} is not backed by file data")
    }

    fn is_mapped(&self, rva: u32, size: u32) -> bool {
        let Some(end) = rva.checked_add(size) else {
            return false;
        };
        let header_end =
            u32::try_from(self.bytes.len().min(PAGE_SIZE as usize)).expect("one page fits in u32");
        if end <= header_end {
            return true;
        }
        self.file.sections.iter().any(|section| {
            let mapped = section.VirtualSize.max(section.SizeOfRawData);
            section
                .VirtualAddress
                .checked_add(mapped)
                .is_some_and(|section_end| rva >= section.VirtualAddress && end <= section_end)
        })
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("validated u32 span"),
    )
}

fn round_to_page(value: u32) -> anyhow::Result<u32> {
    value
        .checked_add(PAGE_SIZE - 1)
        .map(|value| value & !(PAGE_SIZE - 1))
        .ok_or_else(|| anyhow::anyhow!("page-rounded mapping size overflows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PE_OFFSET: usize = 0x80;
    const OPTIONAL_OFFSET: usize = PE_OFFSET + 4 + 20;
    const SECTION_OFFSET: usize = OPTIONAL_OFFSET + 0xe0;

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x600];
        bytes[..2].copy_from_slice(b"MZ");
        put_u32(&mut bytes, 0x3c, PE_OFFSET as u32);
        bytes[PE_OFFSET..PE_OFFSET + 4].copy_from_slice(b"PE\0\0");
        put_u16(&mut bytes, PE_OFFSET + 4, 0x14c);
        put_u16(&mut bytes, PE_OFFSET + 6, 1);
        put_u16(&mut bytes, PE_OFFSET + 20, 0xe0);
        put_u16(&mut bytes, PE_OFFSET + 22, 0x2102);

        put_u16(&mut bytes, OPTIONAL_OFFSET, 0x10b);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 16, 0x1000);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 28, 0x1000_0000);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 32, 0x1000);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 36, 0x200);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 56, 0x2000);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 60, 0x200);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 92, 16);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 8, 0x1000);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 12, 40);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 40, 0x1100);
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 44, 12);

        bytes[SECTION_OFFSET..SECTION_OFFSET + 8].copy_from_slice(b".rdata\0\0");
        put_u32(&mut bytes, SECTION_OFFSET + 8, 0x400);
        put_u32(&mut bytes, SECTION_OFFSET + 12, 0x1000);
        put_u32(&mut bytes, SECTION_OFFSET + 16, 0x400);
        put_u32(&mut bytes, SECTION_OFFSET + 20, 0x200);
        put_u32(&mut bytes, SECTION_OFFSET + 36, 0x4000_0040);

        put_u32(&mut bytes, 0x200, 0x1060);
        put_u32(&mut bytes, 0x20c, 0x1050);
        put_u32(&mut bytes, 0x210, 0x1070);
        bytes[0x250..0x25d].copy_from_slice(b"kernel32.dll\0");
        put_u32(&mut bytes, 0x260, 0x1080);
        put_u32(&mut bytes, 0x270, 0x1080);
        bytes[0x282..0x289].copy_from_slice(b"GetACP\0");

        put_u32(&mut bytes, 0x300, 0x1000);
        put_u32(&mut bytes, 0x304, 12);
        put_u16(&mut bytes, 0x308, 0x3180);
        bytes
    }

    fn validate(bytes: &[u8]) -> anyhow::Result<()> {
        let file = File::parse(bytes)?;
        validate_image_for_loading(&file, bytes)
    }

    #[test]
    fn accepts_a_bounded_import_and_relocation_image() {
        validate(&fixture()).unwrap();

        let mut bytes = fixture();
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 44, 20);
        put_u32(&mut bytes, 0x30c, 0);
        put_u32(&mut bytes, 0x310, 8);
        validate(&bytes).unwrap();
    }

    #[test]
    fn accepts_headers_declared_past_eof_when_records_are_file_backed() {
        let mut bytes = fixture();
        // The section table and data directories are present, but the
        // declared header allocation extends past the end of the file.
        put_u32(&mut bytes, OPTIONAL_OFFSET + 60, 0x1000);
        validate(&bytes).unwrap();
    }

    #[test]
    fn rejects_malformed_import_ranges_and_names() {
        let mut bytes = fixture();
        put_u32(&mut bytes, 0x20c, 0x1fff);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "import DLL name is not backed by file data"
        );

        let mut bytes = fixture();
        put_u32(&mut bytes, 0x260, 0x1ffd);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "import symbol name is not backed by file data"
        );
    }

    #[test]
    fn rejects_malformed_relocation_blocks_types_and_targets() {
        let mut bytes = fixture();
        put_u32(&mut bytes, 0x304, 7);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "base relocation block is smaller than its header"
        );

        let mut bytes = fixture();
        put_u16(&mut bytes, 0x308, 0xa180);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "unsupported base relocation type 10"
        );

        let mut bytes = fixture();
        put_u32(&mut bytes, 0x300, 0x1f00);
        put_u16(&mut bytes, 0x308, 0x3fff);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "base relocation target is outside the mapped image"
        );

        let mut bytes = fixture();
        put_u32(&mut bytes, OPTIONAL_OFFSET + 96 + 44, 20);
        put_u32(&mut bytes, 0x30c, 0);
        put_u32(&mut bytes, 0x310, 12);
        assert_eq!(
            validate(&bytes).unwrap_err().to_string(),
            "base relocation sentinel has size 12, expected 8"
        );
    }
}
