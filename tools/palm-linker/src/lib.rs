use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use object::{
    Architecture, BinaryFormat, Endianness, Object, ObjectKind, ObjectSection, ObjectSymbol,
    RelocationEncoding, RelocationKind, RelocationTarget, SectionIndex, SectionKind,
};
use palm_prc::{FourCC, PrcBuilder, PrcError};

#[derive(Debug)]
pub enum LinkError {
    InvalidElf(object::Error),
    UnsupportedObjectFormat,
    UnsupportedArchitecture,
    UnsupportedEndianness,
    UnsupportedObjectKind,
    MissingEntry(String),
    InvalidSymbolName,
    InvalidSectionName,
    EntryNotInCode(String),
    EntryTooFar(u32),
    UnsupportedSection(String),
    UndefinedSymbol {
        from_section: String,
        symbol: String,
    },
    UnsupportedRelocation {
        section: String,
        offset: u64,
        kind: RelocationKind,
        size: u8,
    },
    InvalidRelocation {
        section: String,
        offset: u64,
    },
    RelocationOutOfRange {
        section: String,
        offset: u64,
    },
    InvalidSectionData(String),
    ImageTooLarge,
    InvalidEntryOffset(u32),
    Prc(PrcError),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidElf(error) => write!(f, "invalid ELF object: {error}"),
            Self::UnsupportedObjectFormat => write!(f, "input is not an ELF object"),
            Self::UnsupportedArchitecture => write!(f, "input is not a 32-bit M68K object"),
            Self::UnsupportedEndianness => write!(f, "M68K object is not big-endian"),
            Self::UnsupportedObjectKind => write!(f, "input is not a relocatable object"),
            Self::MissingEntry(name) => write!(f, "entry symbol {name:?} was not found"),
            Self::InvalidSymbolName => write!(f, "object contains an invalid symbol name"),
            Self::InvalidSectionName => write!(f, "object contains an invalid section name"),
            Self::EntryNotInCode(name) => {
                write!(f, "entry symbol {name:?} is not in executable code")
            }
            Self::EntryTooFar(offset) => {
                write!(
                    f,
                    "entry offset 0x{offset:x} is too far from the code-resource start"
                )
            }
            Self::UnsupportedSection(name) => {
                write!(
                    f,
                    "referenced section {name:?} is not code or read-only data"
                )
            }
            Self::UndefinedSymbol {
                from_section,
                symbol,
            } => write!(
                f,
                "section {from_section:?} references undefined symbol {symbol:?}"
            ),
            Self::UnsupportedRelocation {
                section,
                offset,
                kind,
                size,
            } => write!(
                f,
                "unsupported {kind:?} {size}-bit relocation in {section:?} at 0x{offset:x}"
            ),
            Self::InvalidRelocation { section, offset } => {
                write!(f, "invalid relocation in {section:?} at 0x{offset:x}")
            }
            Self::RelocationOutOfRange { section, offset } => write!(
                f,
                "16-bit PC-relative relocation out of range in {section:?} at 0x{offset:x}"
            ),
            Self::InvalidSectionData(name) => {
                write!(
                    f,
                    "section {name:?} has inconsistent or unsupported contents"
                )
            }
            Self::ImageTooLarge => write!(f, "linked code image is too large"),
            Self::InvalidEntryOffset(offset) => {
                write!(
                    f,
                    "entry offset 0x{offset:x} is outside the linked code image"
                )
            }
            Self::Prc(error) => write!(f, "failed to build PRC: {error}"),
        }
    }
}

impl std::error::Error for LinkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidElf(error) => Some(error),
            Self::Prc(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct LinkedCode {
    pub bytes: Vec<u8>,
    pub entry_offset: u32,
}

pub fn m68k_object_to_prc(
    object_bytes: &[u8],
    entry_symbol: &str,
    database_name: &str,
    creator: FourCC,
    code0_payload: impl Into<Vec<u8>>,
    additional_resources: impl IntoIterator<Item = (FourCC, u16, Vec<u8>)>,
) -> Result<Vec<u8>, LinkError> {
    let linked = link_m68k_object(object_bytes, entry_symbol)?;
    let mut prc =
        PrcBuilder::new(database_name, FourCC::new(*b"appl"), creator).map_err(LinkError::Prc)?;
    prc.add_resource(FourCC::new(*b"code"), 0, code0_payload)
        .map_err(LinkError::Prc)?;
    prc.add_resource(FourCC::new(*b"code"), 1, linked.code_resource_payload()?)
        .map_err(LinkError::Prc)?;
    for (resource_type, id, payload) in additional_resources {
        prc.add_resource(resource_type, id, payload)
            .map_err(LinkError::Prc)?;
    }
    prc.build().map_err(LinkError::Prc)
}

pub fn m68k_object_to_prc_with_empty_globals(
    object_bytes: &[u8],
    entry_symbol: &str,
    database_name: &str,
    creator: FourCC,
    additional_resources: impl IntoIterator<Item = (FourCC, u16, Vec<u8>)>,
) -> Result<Vec<u8>, LinkError> {
    let standard_resources = [
        (FourCC::new(*b"pref"), 0, default_app_pref0_payload()),
        (FourCC::new(*b"data"), 0, empty_data0_payload()),
        (FourCC::new(*b"rloc"), 0, empty_single_code_rloc0_payload()),
    ];
    m68k_object_to_prc(
        object_bytes,
        entry_symbol,
        database_name,
        creator,
        empty_global_code0_payload(),
        standard_resources.into_iter().chain(additional_resources),
    )
}

pub fn empty_global_code0_payload() -> Vec<u8> {
    [
        0x00, 0x00, 0x00, 0x28, // PRC-Tools code-0 header
        0x00, 0x00, 0x00, 0x00, // Total global-data size
        0x00, 0x00, 0x00, 0x08, // Jump-table size
        0x00, 0x00, 0x00, 0x20, // Jump-table offset from A5
        0x00, 0x00, 0x3f, 0x3c, 0x00, 0x01, 0xa9, 0xf0, // Single jump-table entry
    ]
    .to_vec()
}

pub fn empty_data0_payload() -> Vec<u8> {
    let mut payload = vec![0; 43];
    payload[..4].copy_from_slice(&31_u32.to_be_bytes());
    payload
}

pub fn empty_single_code_rloc0_payload() -> Vec<u8> {
    vec![0xff; 4]
}

pub fn default_app_pref0_payload() -> Vec<u8> {
    [
        0x00, 0x1e, // Task priority
        0x00, 0x00, 0x10, 0x00, // Stack size: 4096 bytes
        0x00, 0x00, 0x10, 0x00, // Minimum free heap: 4096 bytes
    ]
    .to_vec()
}

impl LinkedCode {
    pub fn code_resource_payload(&self) -> Result<Vec<u8>, LinkError> {
        let entry_offset = usize::try_from(self.entry_offset)
            .map_err(|_| LinkError::InvalidEntryOffset(self.entry_offset))?;
        if entry_offset >= self.bytes.len() {
            return Err(LinkError::InvalidEntryOffset(self.entry_offset));
        }
        let capacity = self
            .bytes
            .len()
            .checked_add(4)
            .ok_or(LinkError::ImageTooLarge)?;
        let mut payload = Vec::with_capacity(capacity);
        match self.entry_offset {
            0 => payload.extend_from_slice(&self.bytes),
            1..=126 => {
                payload.extend_from_slice(&[0x60, self.entry_offset as u8]);
                payload.extend_from_slice(&self.bytes);
            }
            127..=32766 => {
                payload.extend_from_slice(&[0x60, 0x00]);
                let displacement = u16::try_from(self.entry_offset + 2)
                    .map_err(|_| LinkError::EntryTooFar(self.entry_offset))?;
                payload.extend_from_slice(&displacement.to_be_bytes());
                payload.extend_from_slice(&self.bytes);
            }
            offset => return Err(LinkError::EntryTooFar(offset)),
        }
        Ok(payload)
    }
}

#[derive(Debug)]
struct Relocation {
    offset: u64,
    kind: RelocationKind,
    encoding: RelocationEncoding,
    size: u8,
    target: RelocationTarget,
    addend: i64,
    implicit_addend: bool,
    has_subtractor: bool,
}

#[derive(Debug)]
struct InputSection {
    index: SectionIndex,
    name: String,
    kind: SectionKind,
    address: u64,
    size: u64,
    align: u64,
    data: Vec<u8>,
    relocations: Vec<Relocation>,
}

pub fn link_m68k_object(object_bytes: &[u8], entry_symbol: &str) -> Result<LinkedCode, LinkError> {
    let file = object::File::parse(object_bytes).map_err(LinkError::InvalidElf)?;

    if file.format() != BinaryFormat::Elf {
        return Err(LinkError::UnsupportedObjectFormat);
    }
    if file.architecture() != Architecture::M68k || file.is_64() {
        return Err(LinkError::UnsupportedArchitecture);
    }
    if file.endianness() != Endianness::Big {
        return Err(LinkError::UnsupportedEndianness);
    }
    if file.kind() != ObjectKind::Relocatable {
        return Err(LinkError::UnsupportedObjectKind);
    }

    let mut sections = Vec::new();
    let mut section_positions = HashMap::new();
    for section in file.sections() {
        let name = section
            .name()
            .map_err(|_| LinkError::InvalidSectionName)?
            .to_owned();
        let index = section.index();
        let relocations = section
            .relocations()
            .map(|(offset, relocation)| Relocation {
                offset,
                kind: relocation.kind(),
                encoding: relocation.encoding(),
                size: relocation.size(),
                target: relocation.target(),
                addend: relocation.addend(),
                implicit_addend: relocation.has_implicit_addend(),
                has_subtractor: relocation.subtractor().is_some(),
            })
            .collect();
        let section_data = section
            .uncompressed_data()
            .map_err(LinkError::InvalidElf)?
            .into_owned();

        section_positions.insert(index, sections.len());
        sections.push(InputSection {
            index,
            name,
            kind: section.kind(),
            address: section.address(),
            size: section.size(),
            align: section.align(),
            data: section_data,
            relocations,
        });
    }

    let entry = file
        .symbols()
        .find_map(|symbol| {
            if symbol.name().ok()? != entry_symbol || !symbol.is_definition() {
                return None;
            }
            Some((symbol.section_index()?, symbol.address()))
        })
        .ok_or_else(|| LinkError::MissingEntry(entry_symbol.to_owned()))?;

    let entry_section_position = *section_positions
        .get(&entry.0)
        .ok_or_else(|| LinkError::EntryNotInCode(entry_symbol.to_owned()))?;
    if sections[entry_section_position].kind != SectionKind::Text {
        return Err(LinkError::EntryNotInCode(entry_symbol.to_owned()));
    }

    let mut included = HashSet::new();
    let mut pending = VecDeque::from([entry.0]);
    while let Some(index) = pending.pop_front() {
        if !included.insert(index) {
            continue;
        }

        let position = *section_positions
            .get(&index)
            .ok_or_else(|| LinkError::EntryNotInCode(entry_symbol.to_owned()))?;
        let section = &sections[position];
        if !is_supported_section(section.kind) {
            return Err(LinkError::UnsupportedSection(section.name.clone()));
        }

        for relocation in &section.relocations {
            if relocation.kind == RelocationKind::None {
                continue;
            }
            let target_section = match relocation.target {
                RelocationTarget::Section(index) => index,
                RelocationTarget::Symbol(symbol_index) => {
                    let symbol = file
                        .symbol_by_index(symbol_index)
                        .map_err(LinkError::InvalidElf)?;
                    match symbol.section_index() {
                        Some(index) => index,
                        None => {
                            let name = symbol
                                .name()
                                .map_err(|_| LinkError::InvalidSymbolName)?
                                .to_owned();
                            return Err(LinkError::UndefinedSymbol {
                                from_section: section.name.clone(),
                                symbol: name,
                            });
                        }
                    }
                }
                RelocationTarget::Absolute => {
                    return Err(unsupported_relocation(section, relocation));
                }
                _ => return Err(unsupported_relocation(section, relocation)),
            };
            if !section_positions.contains_key(&target_section) {
                return Err(unsupported_relocation(section, relocation));
            }
            pending.push_back(target_section);
        }
    }

    let mut section_offsets = HashMap::new();
    let mut image = Vec::new();
    for section in &sections {
        if !included.contains(&section.index) {
            continue;
        }
        if !is_supported_section(section.kind) || section.data.len() as u64 != section.size {
            return Err(LinkError::InvalidSectionData(section.name.clone()));
        }

        let aligned_len = align_up(image.len(), section.align)?;
        image.resize(aligned_len, 0);
        let offset = u64::try_from(image.len()).map_err(|_| LinkError::ImageTooLarge)?;
        section_offsets.insert(section.index, offset);
        image.extend_from_slice(&section.data);
    }

    for section in &sections {
        if !included.contains(&section.index) {
            continue;
        }
        let section_base = *section_offsets
            .get(&section.index)
            .ok_or_else(|| LinkError::InvalidSectionData(section.name.clone()))?;

        for relocation in &section.relocations {
            if relocation.kind == RelocationKind::None {
                continue;
            }
            if relocation.kind != RelocationKind::Relative
                && relocation.kind != RelocationKind::PltRelative
                || relocation.encoding != RelocationEncoding::Generic
                || relocation.size != 16
                || relocation.implicit_addend
                || relocation.has_subtractor
            {
                return Err(unsupported_relocation(section, relocation));
            }

            let symbol_address = match relocation.target {
                RelocationTarget::Section(index) => *section_offsets
                    .get(&index)
                    .ok_or_else(|| unsupported_relocation(section, relocation))?,
                RelocationTarget::Symbol(symbol_index) => {
                    let symbol = file
                        .symbol_by_index(symbol_index)
                        .map_err(LinkError::InvalidElf)?;
                    let target_index = match symbol.section_index() {
                        Some(index) => index,
                        None => {
                            let name = symbol
                                .name()
                                .map_err(|_| LinkError::InvalidSymbolName)?
                                .to_owned();
                            return Err(LinkError::UndefinedSymbol {
                                from_section: section.name.clone(),
                                symbol: name,
                            });
                        }
                    };
                    let target = *section_offsets
                        .get(&target_index)
                        .ok_or_else(|| unsupported_relocation(section, relocation))?;
                    let target_section = &sections[section_positions[&target_index]];
                    let symbol_offset = symbol
                        .address()
                        .checked_sub(target_section.address)
                        .ok_or_else(|| unsupported_relocation(section, relocation))?;
                    target
                        .checked_add(symbol_offset)
                        .ok_or(LinkError::ImageTooLarge)?
                }
                RelocationTarget::Absolute => {
                    return Err(unsupported_relocation(section, relocation));
                }
                _ => return Err(unsupported_relocation(section, relocation)),
            };

            let place = section_base
                .checked_add(relocation.offset)
                .ok_or(LinkError::ImageTooLarge)?;
            let place_end = place.checked_add(2).ok_or(LinkError::ImageTooLarge)?;
            let section_end = section_base
                .checked_add(section.size)
                .ok_or(LinkError::ImageTooLarge)?;
            if relocation
                .offset
                .checked_add(2)
                .is_none_or(|end| end > section.size)
                || place_end > section_end
                || place_end > image.len() as u64
            {
                return Err(LinkError::InvalidRelocation {
                    section: section.name.clone(),
                    offset: relocation.offset,
                });
            }
            let value =
                i128::from(symbol_address) + i128::from(relocation.addend) - i128::from(place);
            let value = i16::try_from(value).map_err(|_| LinkError::RelocationOutOfRange {
                section: section.name.clone(),
                offset: relocation.offset,
            })?;
            let bytes = value.to_be_bytes();
            image[place as usize..place_end as usize].copy_from_slice(&bytes);
        }
    }

    let entry_section = &sections[entry_section_position];
    let entry_section_offset = entry
        .1
        .checked_sub(entry_section.address)
        .ok_or_else(|| LinkError::EntryNotInCode(entry_symbol.to_owned()))?;
    if entry_section_offset >= entry_section.size {
        return Err(LinkError::EntryNotInCode(entry_symbol.to_owned()));
    }
    let entry_offset = section_offsets[&entry.0]
        .checked_add(entry_section_offset)
        .ok_or(LinkError::ImageTooLarge)?;
    let entry_offset = u32::try_from(entry_offset).map_err(|_| LinkError::ImageTooLarge)?;
    Ok(LinkedCode {
        bytes: image,
        entry_offset,
    })
}

fn is_supported_section(kind: SectionKind) -> bool {
    matches!(
        kind,
        SectionKind::Text | SectionKind::ReadOnlyData | SectionKind::ReadOnlyString
    )
}

fn align_up(value: usize, alignment: u64) -> Result<usize, LinkError> {
    let alignment = usize::try_from(alignment.max(1)).map_err(|_| LinkError::ImageTooLarge)?;
    if !alignment.is_power_of_two() {
        return Err(LinkError::ImageTooLarge);
    }
    value
        .checked_add(alignment - 1)
        .map(|aligned| aligned & !(alignment - 1))
        .ok_or(LinkError::ImageTooLarge)
}

fn unsupported_relocation(section: &InputSection, relocation: &Relocation) -> LinkError {
    LinkError::UnsupportedRelocation {
        section: section.name.clone(),
        offset: relocation.offset,
        kind: relocation.kind,
        size: relocation.size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use object::write::{
        Object as WriteObject, Relocation as WriteRelocation, Symbol as WriteSymbol,
    };
    use object::{RelocationFlags, SymbolFlags, SymbolKind, SymbolScope};

    #[test]
    fn aligns_section_offsets_to_power_of_two_boundaries() {
        assert_eq!(align_up(3, 4).unwrap(), 4);
        assert_eq!(align_up(8, 4).unwrap(), 8);
        assert_eq!(align_up(3, 0).unwrap(), 3);
    }

    #[test]
    fn rejects_non_power_of_two_section_alignment() {
        assert!(matches!(align_up(0, 3), Err(LinkError::ImageTooLarge)));
    }

    fn object_with_relocation(kind: RelocationKind, size: u8, offset: u64) -> Vec<u8> {
        let mut object = WriteObject::new(BinaryFormat::Elf, Architecture::M68k, Endianness::Big);
        let entry_section =
            object.add_section(Vec::new(), b".text.entry".to_vec(), SectionKind::Text);
        let target_section =
            object.add_section(Vec::new(), b".text.target".to_vec(), SectionKind::Text);
        object.append_section_data(entry_section, &[0x4e, 0xba, 0, 0, 0x4e, 0x75], 2);
        object.append_section_data(target_section, &[0x4e, 0x75], 2);

        let _entry = object.add_symbol(WriteSymbol {
            name: b"entry".to_vec(),
            value: 0,
            size: 6,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: object::write::SymbolSection::Section(entry_section),
            flags: SymbolFlags::None,
        });
        let target = object.add_symbol(WriteSymbol {
            name: b"target".to_vec(),
            value: 0,
            size: 2,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: object::write::SymbolSection::Section(target_section),
            flags: SymbolFlags::None,
        });
        object
            .add_relocation(
                entry_section,
                WriteRelocation {
                    offset,
                    symbol: target,
                    addend: 0,
                    flags: RelocationFlags::Generic {
                        kind,
                        encoding: RelocationEncoding::Generic,
                        size,
                    },
                },
            )
            .unwrap();
        object.write().unwrap()
    }

    fn object_with_read_only_string() -> Vec<u8> {
        let mut object = WriteObject::new(BinaryFormat::Elf, Architecture::M68k, Endianness::Big);
        let entry_section =
            object.add_section(Vec::new(), b".text.entry".to_vec(), SectionKind::Text);
        let string_section = object.add_section(
            Vec::new(),
            b".rodata.hello".to_vec(),
            SectionKind::ReadOnlyString,
        );
        object.append_section_data(entry_section, &[0x41, 0xfa, 0, 0, 0x4e, 0x75], 2);
        object.append_section_data(string_section, b"Hello, world!", 1);

        let _entry = object.add_symbol(WriteSymbol {
            name: b"entry".to_vec(),
            value: 0,
            size: 6,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: object::write::SymbolSection::Section(entry_section),
            flags: SymbolFlags::None,
        });
        let string = object.add_symbol(WriteSymbol {
            name: b"hello_message".to_vec(),
            value: 0,
            size: 13,
            kind: SymbolKind::Data,
            scope: SymbolScope::Compilation,
            weak: false,
            section: object::write::SymbolSection::Section(string_section),
            flags: SymbolFlags::None,
        });
        object
            .add_relocation(
                entry_section,
                WriteRelocation {
                    offset: 2,
                    symbol: string,
                    addend: 0,
                    flags: RelocationFlags::Generic {
                        kind: RelocationKind::Relative,
                        encoding: RelocationEncoding::Generic,
                        size: 16,
                    },
                },
            )
            .unwrap();
        object.write().unwrap()
    }

    fn resource_payload<'a>(prc: &'a [u8], resource_type: &[u8; 4], id: u16) -> &'a [u8] {
        let count = usize::from(u16::from_be_bytes([prc[76], prc[77]]));
        let directory_end = 78 + count * 10;
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let entry = 78 + index * 10;
            let kind: [u8; 4] = prc[entry..entry + 4].try_into().unwrap();
            let resource_id = u16::from_be_bytes([prc[entry + 4], prc[entry + 5]]);
            let offset =
                u32::from_be_bytes(prc[entry + 6..entry + 10].try_into().unwrap()) as usize;
            entries.push((kind, resource_id, offset));
        }

        let (_, _, offset) = entries
            .iter()
            .find(|(kind, resource_id, _)| kind == resource_type && *resource_id == id)
            .unwrap();
        let end = entries
            .iter()
            .map(|(_, _, candidate)| *candidate)
            .filter(|candidate| candidate > offset)
            .min()
            .unwrap_or(prc.len());
        assert!(*offset >= directory_end);
        &prc[*offset..end]
    }

    #[test]
    fn resolves_pc_relative_call_to_linked_section() {
        let object = object_with_relocation(RelocationKind::PltRelative, 16, 2);
        let linked = link_m68k_object(&object, "entry").unwrap();

        assert_eq!(linked.entry_offset, 0);
        assert_eq!(&linked.bytes[2..4], &[0, 4]);
        assert_eq!(&linked.bytes[6..], &[0x4e, 0x75]);
    }

    #[test]
    fn rejects_absolute_code_relocations() {
        let object = object_with_relocation(RelocationKind::Absolute, 32, 2);

        assert!(matches!(
            link_m68k_object(&object, "entry"),
            Err(LinkError::UnsupportedRelocation { .. })
        ));
    }

    #[test]
    fn rejects_relocations_that_cross_section_boundaries() {
        let object = object_with_relocation(RelocationKind::PltRelative, 16, 5);

        assert!(matches!(
            link_m68k_object(&object, "entry"),
            Err(LinkError::InvalidRelocation { .. })
        ));
    }

    #[test]
    fn emits_a_branch_to_the_code_resource_entry() {
        let code = LinkedCode {
            bytes: vec![0; 128],
            entry_offset: 127,
        };
        let payload = code.code_resource_payload().unwrap();

        assert_eq!(&payload[..4], &[0x60, 0x00, 0x00, 0x81]);
        assert_eq!(payload.len(), 132);
    }

    #[test]
    fn emits_empty_global_resources_in_prc_tools_layout() {
        assert_eq!(
            empty_global_code0_payload(),
            [
                0x00, 0x00, 0x00, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00,
                0x00, 0x20, 0x00, 0x00, 0x3f, 0x3c, 0x00, 0x01, 0xa9, 0xf0
            ]
        );

        let data0 = empty_data0_payload();
        assert_eq!(data0.len(), 43);
        assert_eq!(&data0[..4], &[0x00, 0x00, 0x00, 0x1f]);
        assert!(data0[4..].iter().all(|byte| *byte == 0));
        assert_eq!(empty_single_code_rloc0_payload(), [0xff; 4]);
    }

    #[test]
    fn rejects_entries_outside_the_branch_range() {
        let code = LinkedCode {
            bytes: vec![0; 32768],
            entry_offset: 32767,
        };

        assert!(matches!(
            code.code_resource_payload(),
            Err(LinkError::EntryTooFar(32767))
        ));
    }

    #[test]
    fn rejects_entry_offsets_outside_the_linked_image() {
        let code = LinkedCode {
            bytes: vec![0x4e, 0x75],
            entry_offset: 2,
        };

        assert!(matches!(
            code.code_resource_payload(),
            Err(LinkError::InvalidEntryOffset(2))
        ));
    }

    #[test]
    fn packages_linked_code_and_custom_code_zero_in_a_prc() {
        let object = object_with_relocation(RelocationKind::PltRelative, 16, 2);
        let prc = m68k_object_to_prc(
            &object,
            "entry",
            "Palm Rust",
            FourCC::new(*b"TEST"),
            vec![0x12, 0x34],
            std::iter::empty(),
        )
        .unwrap();

        assert_eq!(u16::from_be_bytes([prc[76], prc[77]]), 2);
        assert_eq!(&prc[78..82], b"code");
        assert_eq!(u16::from_be_bytes([prc[82], prc[83]]), 0);
        assert_eq!(&prc[88..92], b"code");
        assert_eq!(u16::from_be_bytes([prc[92], prc[93]]), 1);
        let code0_offset = u32::from_be_bytes(prc[84..88].try_into().unwrap()) as usize;
        let code1_offset = u32::from_be_bytes(prc[94..98].try_into().unwrap()) as usize;
        assert_eq!(&prc[code0_offset..code1_offset], &[0x12, 0x34]);
        assert_eq!(
            &prc[code1_offset..],
            &[0x4e, 0xba, 0x00, 0x04, 0x4e, 0x75, 0x4e, 0x75]
        );
    }

    #[test]
    fn packages_read_only_hello_text_with_empty_global_resources() {
        let object = object_with_read_only_string();
        let prc = m68k_object_to_prc_with_empty_globals(
            &object,
            "entry",
            "Palm Rust",
            FourCC::new(*b"TEST"),
            std::iter::empty(),
        )
        .unwrap();

        assert_eq!(
            resource_payload(&prc, b"code", 0),
            empty_global_code0_payload()
        );
        assert_eq!(resource_payload(&prc, b"data", 0), empty_data0_payload());
        assert_eq!(
            resource_payload(&prc, b"rloc", 0),
            empty_single_code_rloc0_payload()
        );
        assert_eq!(
            resource_payload(&prc, b"pref", 0),
            default_app_pref0_payload()
        );
        assert!(
            resource_payload(&prc, b"code", 1)
                .windows(b"Hello, world!".len())
                .any(|window| window == b"Hello, world!")
        );
    }
}
