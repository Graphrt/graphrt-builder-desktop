//! Parquet files: row count and the top-level columns with a kind, read from the footer.
//!
//! A Parquet file ends with its metadata (`FileMetaData`, Thrift compact protocol), then the
//! metadata's length (4 bytes, little-endian) and the magic `PAR1`. Only that footer is
//! read, never the data pages, so a file of a gigabyte costs one seek and a few kilobytes.
//! The footer is untrusted input: every read is bounds-checked, lengths are capped and
//! nesting is limited, so a broken file gives a short reason, never a panic.
//!
//! The decoder below is the small part of Thrift compact this needs (no `parquet` / `arrow`
//! crate): `FileMetaData.schema` (field 2) and `FileMetaData.num_rows` (field 3) are read,
//! everything else is skipped by its wire type. Column statistics (which hold min / max
//! cell values) come after these fields and are never decoded.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{render_columns, Column, ValueKind};

/// `PAR1`: first and last 4 bytes of a plain Parquet file.
const MAGIC: &[u8; 4] = b"PAR1";
/// `PARE`: the last 4 bytes of a file whose footer is encrypted.
const ENCRYPTED_MAGIC: &[u8; 4] = b"PARE";
/// Largest footer read; real ones are kilobytes, a few megabytes with thousands of columns.
const MAX_FOOTER_BYTES: u64 = 16 * 1024 * 1024;
/// Deepest nesting of structs, lists and maps the decoder follows.
const MAX_DEPTH: usize = 32;

/// The structure lines of a Parquet file; pushes the top-level column names to `column_names`.
///
/// # Errors
/// A short reason when the file cannot be read or is not a plain Parquet file.
pub(super) fn structure(path: &Path, column_names: &mut Vec<Column>) -> Result<String, String> {
    let footer = read_footer(path)?;
    let schema = decode_schema(&footer)?;
    column_names.extend(schema.columns.iter().cloned());
    Ok(schema.note_line())
}

/// What the note says about one Parquet file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParquetSchema {
    /// `None` when the footer does not give it.
    pub rows: Option<i64>,
    /// Top-level columns, in file order.
    pub columns: Vec<Column>,
}

impl ParquetSchema {
    fn note_line(&self) -> String {
        let rows = match self.rows {
            Some(rows) => format!("{rows} rows"),
            None => "row count not given".to_owned(),
        };
        if self.columns.is_empty() {
            return format!("- Parquet, {rows}, no columns");
        }
        format!("- Parquet, {rows}, {} columns: {}", self.columns.len(), render_columns(&self.columns))
    }
}

/// The footer bytes (`FileMetaData`) of the Parquet file at `path`.
fn read_footer(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let file_len = file.metadata().map_err(|error| error.to_string())?.len();
    // Leading magic + footer length + trailing magic.
    if file_len < 12 {
        return Err("not a Parquet file (too short)".to_owned());
    }
    let mut head = [0u8; 4];
    file.read_exact(&mut head).map_err(|error| error.to_string())?;
    let mut tail = [0u8; 8];
    file.seek(SeekFrom::Start(file_len - 8)).map_err(|error| error.to_string())?;
    file.read_exact(&mut tail).map_err(|error| error.to_string())?;
    let (length_bytes, magic) = tail.split_at(4);
    if magic == ENCRYPTED_MAGIC {
        return Err("encrypted Parquet file".to_owned());
    }
    if magic != MAGIC || &head != MAGIC {
        return Err("not a Parquet file (no PAR1 marker)".to_owned());
    }
    let mut length = [0u8; 4];
    length.copy_from_slice(length_bytes);
    let footer_len = u64::from(u32::from_le_bytes(length));
    if footer_len == 0 || footer_len > MAX_FOOTER_BYTES {
        return Err(format!("Parquet footer of {footer_len} bytes is not readable here"));
    }
    if footer_len > file_len - 12 {
        return Err("Parquet footer is longer than the file (truncated file?)".to_owned());
    }
    file.seek(SeekFrom::Start(file_len - 8 - footer_len)).map_err(|error| error.to_string())?;
    let footer_len = usize::try_from(footer_len).map_err(|error| error.to_string())?;
    let mut footer = vec![0u8; footer_len];
    file.read_exact(&mut footer).map_err(|error| error.to_string())?;
    Ok(footer)
}

/// Thrift compact wire types (the low nibble of a field header or list header).
mod wire {
    pub const STOP: u8 = 0;
    pub const BOOL_TRUE: u8 = 1;
    pub const BOOL_FALSE: u8 = 2;
    pub const BYTE: u8 = 3;
    pub const I16: u8 = 4;
    pub const I32: u8 = 5;
    pub const I64: u8 = 6;
    pub const DOUBLE: u8 = 7;
    pub const BINARY: u8 = 8;
    pub const LIST: u8 = 9;
    pub const SET: u8 = 10;
    pub const MAP: u8 = 11;
    pub const STRUCT: u8 = 12;
}

/// A field header: its id and wire type. A bool field carries its value in the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FieldHeader {
    pub id: i16,
    pub wire_type: u8,
}

/// Reads Thrift compact values from a byte slice, never past its end.
pub(super) struct CompactReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> CompactReader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    fn byte(&mut self) -> Result<u8, String> {
        let byte = *self.bytes.get(self.position).ok_or_else(truncated)?;
        self.position += 1;
        Ok(byte)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self.position.checked_add(count).ok_or_else(truncated)?;
        let slice = self.bytes.get(self.position..end).ok_or_else(truncated)?;
        self.position = end;
        Ok(slice)
    }

    /// An unsigned LEB128 varint of at most 10 bytes.
    pub(super) fn varint(&mut self) -> Result<u64, String> {
        let mut value: u64 = 0;
        for index in 0..10 {
            let byte = self.byte()?;
            let bits = u64::from(byte & 0x7f);
            if index == 9 && bits > 1 {
                return Err("Parquet footer has a number that is too large".to_owned());
            }
            value |= bits << (7 * index);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("Parquet footer has a number that is too long".to_owned())
    }

    /// A zigzag varint (`i16`, `i32` and `i64` are all written this way).
    pub(super) fn zigzag(&mut self) -> Result<i64, String> {
        let raw = self.varint()?;
        // `raw >> 1` fits in 63 bits, so the cast cannot wrap.
        let magnitude = (raw >> 1) as i64;
        Ok(if raw & 1 == 0 { magnitude } else { -magnitude - 1 })
    }

    pub(super) fn i32(&mut self) -> Result<i32, String> {
        i32::try_from(self.zigzag()?).map_err(|_| "Parquet footer has an i32 out of range".to_owned())
    }

    fn i16(&mut self) -> Result<i16, String> {
        i16::try_from(self.zigzag()?).map_err(|_| "Parquet footer has a field id out of range".to_owned())
    }

    /// A length-prefixed byte string.
    pub(super) fn binary(&mut self) -> Result<&'a [u8], String> {
        let length = usize::try_from(self.varint()?).map_err(|_| truncated())?;
        self.take(length)
    }

    /// The next field header of a struct, `None` at its stop byte. `last_id` is the id of the
    /// previous field of the same struct (0 at its start): short headers give a delta to it.
    pub(super) fn field_header(&mut self, last_id: &mut i16) -> Result<Option<FieldHeader>, String> {
        let byte = self.byte()?;
        let wire_type = byte & 0x0f;
        if wire_type == wire::STOP {
            return Ok(None);
        }
        let delta = byte >> 4;
        let id = if delta == 0 {
            self.i16()?
        } else {
            last_id
                .checked_add(i16::from(delta))
                .ok_or_else(|| "Parquet footer has a field id out of range".to_owned())?
        };
        *last_id = id;
        Ok(Some(FieldHeader { id, wire_type }))
    }

    /// A list or set header: element wire type and element count. Each element takes at
    /// least one byte, so a count beyond the bytes left is refused.
    fn list_header(&mut self) -> Result<(u8, usize), String> {
        let byte = self.byte()?;
        let element_type = byte & 0x0f;
        let short_size = byte >> 4;
        let size = if short_size == 15 {
            usize::try_from(self.varint()?).map_err(|_| truncated())?
        } else {
            usize::from(short_size)
        };
        if size > self.remaining() {
            return Err(truncated());
        }
        Ok((element_type, size))
    }

    /// Skips the value of a struct field of `wire_type` (bools are in the header already).
    pub(super) fn skip_field(&mut self, wire_type: u8, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("Parquet footer is nested too deeply".to_owned());
        }
        match wire_type {
            wire::BOOL_TRUE | wire::BOOL_FALSE => Ok(()),
            wire::BYTE => self.byte().map(drop),
            wire::I16 | wire::I32 | wire::I64 => self.varint().map(drop),
            wire::DOUBLE => self.take(8).map(drop),
            wire::BINARY => self.binary().map(drop),
            wire::LIST | wire::SET => {
                let (element_type, size) = self.list_header()?;
                for _ in 0..size {
                    self.skip_element(element_type, depth + 1)?;
                }
                Ok(())
            }
            wire::MAP => {
                let size = usize::try_from(self.varint()?).map_err(|_| truncated())?;
                if size == 0 {
                    return Ok(());
                }
                // Each entry is a key and a value of at least one byte each.
                if size > self.remaining() / 2 {
                    return Err(truncated());
                }
                let types = self.byte()?;
                let (key_type, value_type) = (types >> 4, types & 0x0f);
                for _ in 0..size {
                    self.skip_element(key_type, depth + 1)?;
                    self.skip_element(value_type, depth + 1)?;
                }
                Ok(())
            }
            wire::STRUCT => self.skip_struct(depth + 1),
            other => Err(format!("Parquet footer has an unknown value type {other}")),
        }
    }

    /// Skips one element of a list, set or map: there a bool is one byte of its own.
    fn skip_element(&mut self, wire_type: u8, depth: usize) -> Result<(), String> {
        match wire_type {
            wire::BOOL_TRUE | wire::BOOL_FALSE => self.byte().map(drop),
            other => self.skip_field(other, depth),
        }
    }

    /// Skips the fields of a struct up to and including its stop byte.
    pub(super) fn skip_struct(&mut self, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err("Parquet footer is nested too deeply".to_owned());
        }
        let mut last_id = 0;
        while let Some(header) = self.field_header(&mut last_id)? {
            self.skip_field(header.wire_type, depth)?;
        }
        Ok(())
    }
}

fn truncated() -> String {
    "Parquet footer ends too early".to_owned()
}

/// One `SchemaElement`, with the fields the note needs.
#[derive(Debug, Clone, Default)]
struct SchemaElement {
    /// Physical type: BOOLEAN 0, INT32 1, INT64 2, INT96 3, FLOAT 4, DOUBLE 5, BYTE_ARRAY 6,
    /// FIXED_LEN_BYTE_ARRAY 7. `None` on groups.
    physical_type: Option<i32>,
    name: String,
    num_children: i32,
    converted_type: Option<i32>,
    /// The id of the `LogicalType` union member that is set (STRING 1, DECIMAL 5, DATE 6, …).
    logical_type: Option<i16>,
}

impl SchemaElement {
    fn read(reader: &mut CompactReader<'_>) -> Result<Self, String> {
        let mut element = Self::default();
        let mut last_id = 0;
        while let Some(header) = reader.field_header(&mut last_id)? {
            match (header.id, header.wire_type) {
                (1, wire::I32) => element.physical_type = Some(reader.i32()?),
                (4, wire::BINARY) => element.name = String::from_utf8_lossy(reader.binary()?).trim().to_owned(),
                (5, wire::I32) => element.num_children = reader.i32()?,
                (6, wire::I32) => element.converted_type = Some(reader.i32()?),
                (10, wire::STRUCT) => element.logical_type = read_union_member(reader)?,
                (_, wire_type) => reader.skip_field(wire_type, 1)?,
            }
        }
        if element.num_children < 0 {
            return Err("Parquet schema has a negative child count".to_owned());
        }
        Ok(element)
    }

    /// The note's kind of a top-level column; `None` for a leaf without a type.
    fn kind(&self) -> Option<ValueKind> {
        // Lists, maps and structs.
        if self.num_children > 0 {
            return Some(ValueKind::Text);
        }
        let by_logical = self.logical_type.and_then(|id| match id {
            // DECIMAL, INTEGER, FLOAT16.
            5 | 10 | 15 => Some(ValueKind::Number),
            // DATE, TIMESTAMP.
            6 | 8 => Some(ValueKind::Date),
            // STRING, ENUM, TIME (of day), JSON, BSON, UUID.
            1 | 4 | 7 | 12 | 13 | 14 => Some(ValueKind::Text),
            _ => None,
        });
        let by_converted = || {
            self.converted_type.and_then(|id| match id {
                // DECIMAL, UINT_8 … INT_64.
                5 | 11..=18 => Some(ValueKind::Number),
                // DATE, TIMESTAMP_MILLIS, TIMESTAMP_MICROS.
                6 | 9 | 10 => Some(ValueKind::Date),
                // UTF8, ENUM, TIME_MILLIS, TIME_MICROS, JSON, BSON, INTERVAL.
                0 | 4 | 7 | 8 | 19..=21 => Some(ValueKind::Text),
                _ => None,
            })
        };
        let by_physical = || {
            self.physical_type.and_then(|id| match id {
                0 => Some(ValueKind::Boolean),
                1 | 2 | 4 | 5 => Some(ValueKind::Number),
                // INT96: the legacy timestamp.
                3 => Some(ValueKind::Date),
                6 | 7 => Some(ValueKind::Text),
                _ => None,
            })
        };
        by_logical.or_else(by_converted).or_else(by_physical)
    }
}

/// The id of the member set in a Thrift union (a struct with one field), skipping its value.
fn read_union_member(reader: &mut CompactReader<'_>) -> Result<Option<i16>, String> {
    let mut member = None;
    let mut last_id = 0;
    while let Some(header) = reader.field_header(&mut last_id)? {
        member.get_or_insert(header.id);
        reader.skip_field(header.wire_type, 2)?;
    }
    Ok(member)
}

/// The row count and top-level columns of a `FileMetaData` footer.
///
/// # Errors
/// A short reason when the footer is malformed or has no schema.
pub(super) fn decode_schema(footer: &[u8]) -> Result<ParquetSchema, String> {
    let mut reader = CompactReader::new(footer);
    let mut elements: Option<Vec<SchemaElement>> = None;
    let mut rows = None;
    let mut last_id = 0;
    while let Some(header) = reader.field_header(&mut last_id)? {
        match (header.id, header.wire_type) {
            (2, wire::LIST) => {
                let (element_type, size) = reader.list_header()?;
                if element_type != wire::STRUCT {
                    return Err("Parquet schema is not a list of elements".to_owned());
                }
                // `size` is only bounded by the footer length: do not trust it for the allocation.
                let mut list = Vec::with_capacity(size.min(1024));
                for _ in 0..size {
                    list.push(SchemaElement::read(&mut reader)?);
                }
                elements = Some(list);
            }
            (3, wire::I64) => rows = Some(reader.zigzag()?),
            (_, wire_type) => reader.skip_field(wire_type, 0)?,
        }
        // Row groups, key-value metadata and statistics follow: nothing more is needed.
        if elements.is_some() && rows.is_some() {
            break;
        }
    }
    let elements = elements.ok_or_else(|| "Parquet footer has no schema".to_owned())?;
    Ok(ParquetSchema { rows, columns: top_level_columns(&elements)? })
}

/// The root's children, each with its whole subtree skipped (elements are depth-first).
fn top_level_columns(elements: &[SchemaElement]) -> Result<Vec<Column>, String> {
    let (root, rest) = elements.split_first().ok_or_else(|| "Parquet schema is empty".to_owned())?;
    let count = usize::try_from(root.num_children).map_err(|_| "Parquet schema is malformed".to_owned())?;
    let mut columns = Vec::with_capacity(count.min(rest.len()));
    let mut index = 0;
    for _ in 0..count {
        let element = rest.get(index).ok_or_else(|| "Parquet schema has fewer columns than it says".to_owned())?;
        columns.push(Column { name: element.name.clone(), kind: element.kind(), holds_contact: false });
        // Step over the element and all its descendants.
        let mut pending: usize = 1;
        while pending > 0 {
            let current = rest.get(index).ok_or_else(|| "Parquet schema has fewer columns than it says".to_owned())?;
            pending -= 1;
            // `num_children` is checked non-negative in `SchemaElement::read`.
            pending = pending.saturating_add(usize::try_from(current.num_children).unwrap_or(0));
            index += 1;
        }
    }
    Ok(columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_varints_and_zigzag() {
        assert_eq!(CompactReader::new(&[0x96, 0x01]).varint().unwrap(), 150);
        assert_eq!(CompactReader::new(&[0x00]).zigzag().unwrap(), 0);
        assert_eq!(CompactReader::new(&[0x03]).zigzag().unwrap(), -2);
        assert_eq!(CompactReader::new(&[0x0a]).zigzag().unwrap(), 5);
        let max = [0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
        assert_eq!(CompactReader::new(&max).zigzag().unwrap(), i64::MAX);
        let min = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
        assert_eq!(CompactReader::new(&min).zigzag().unwrap(), i64::MIN);
    }

    #[test]
    fn refuses_long_unterminated_and_out_of_range_varints() {
        assert!(CompactReader::new(&[0xff; 11]).varint().is_err());
        assert!(CompactReader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]).varint().is_err());
        assert!(CompactReader::new(&[0x80, 0x80]).varint().is_err());
        // 2^32 as zigzag does not fit an i32.
        assert!(CompactReader::new(&[0x80, 0x80, 0x80, 0x80, 0x20]).i32().is_err());
        // A binary longer than the bytes left.
        assert!(CompactReader::new(&[0x05, b'a', b'b']).binary().is_err());
    }

    #[test]
    fn reads_bool_fields_skips_a_nested_struct_and_follows_long_field_ids() {
        let bytes = [
            0x11, // field 1, bool true
            0x12, // field 2, bool false
            0x1c, // field 3, struct {
            0x15, 0x0a, //   field 1, i32 5
            0x19, 0x2c, //   field 2, list of 2 structs
            0x15, 0x02, 0x00, //     { field 1: 1 }
            0x00, //     { }
            0x1b, 0x02, 0x85, 0x01, b'a', 0x02, 0x01, b'b', 0x04, //   field 3, map {a: 1, b: 2}
            0x1a, 0x21, 0x01, 0x02, //   field 4, set of 2 bools (one byte each)
            0x00, // }
            0x05, 0x28, 0x0e, // field 20 (long header), i32 7
            0x00, // stop
        ];
        let mut reader = CompactReader::new(&bytes);
        let mut last_id = 0;
        let mut seen = Vec::new();
        while let Some(header) = reader.field_header(&mut last_id).unwrap() {
            match header.id {
                20 => seen.push((20, i64::from(reader.i32().unwrap()))),
                id => {
                    seen.push((id, i64::from(header.wire_type)));
                    reader.skip_field(header.wire_type, 0).unwrap();
                }
            }
        }
        assert_eq!(seen, [(1, 1), (2, 2), (3, 12), (20, 7)]);
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn refuses_deep_nesting_and_huge_counts_without_overflowing() {
        let deep = vec![0x1c; 10_000];
        assert!(CompactReader::new(&deep).skip_struct(0).is_err());
        // A list claiming 1000 elements in 2 bytes.
        let mut reader = CompactReader::new(&[0xf5, 0xe8, 0x07, 0x00]);
        assert!(reader.skip_field(wire::LIST, 0).is_err());
        // A map claiming 2^40 entries.
        let mut reader = CompactReader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x20, 0x55]);
        assert!(reader.skip_field(wire::MAP, 0).is_err());
        assert!(CompactReader::new(&[0x0d]).skip_struct(0).is_err());
    }

    /// `FileMetaData { version: 2, schema: [root(2), id INT32, paid BOOLEAN …], num_rows: 5 }`
    /// with unknown fields of several types around the known ones.
    fn hand_built_footer() -> Vec<u8> {
        let mut bytes = vec![0x15, 0x04]; // field 1, version 2
        bytes.extend([0x19, 0x3c]); // field 2, list of 3 structs
        bytes.extend([0x48, 0x06]); // root: field 4 name
        bytes.extend(b"schema");
        bytes.extend([0x15, 0x04, 0x00]); // field 5, num_children 2; stop
        bytes.extend([0x15, 0x02, 0x38, 0x02]); // field 1 type INT32; field 4 name
        bytes.extend(b"id");
        bytes.extend([0x00]);
        bytes.extend([0x15, 0x00, 0x21, 0x18, 0x04]); // type BOOLEAN; field 3 as a bool (unknown); name
        bytes.extend(b"paid");
        bytes.extend([0x0c, 0x28, 0x19, 0x15, 0x04, 0x00]); // field 20 struct { list [2] }
        bytes.extend([0x00]);
        bytes.extend([0x16, 0x0a]); // field 3, num_rows 5
        bytes.extend([0x19, 0x0c, 0x00]); // field 4, empty list; stop
        bytes
    }

    #[test]
    fn decodes_a_hand_built_footer() {
        let schema = decode_schema(&hand_built_footer()).unwrap();
        assert_eq!(schema.rows, Some(5));
        assert_eq!(
            schema.columns,
            [
                Column { name: "id".to_owned(), kind: Some(ValueKind::Number), holds_contact: false },
                Column { name: "paid".to_owned(), kind: Some(ValueKind::Boolean), holds_contact: false },
            ]
        );
        assert_eq!(schema.note_line(), "- Parquet, 5 rows, 2 columns: id (number), paid (boolean)");
    }

    #[test]
    fn every_cut_of_a_footer_gives_an_error_not_a_panic() {
        let footer = hand_built_footer();
        // Up to the end of the schema list (the row count follows it).
        for end in 0..footer.len() - 5 {
            assert!(decode_schema(&footer[..end]).is_err(), "cut at {end} decoded");
        }
        for seed in 0u8..=255 {
            let garbage: Vec<u8> = (0..64u8).map(|index| index.wrapping_mul(seed).wrapping_add(seed)).collect();
            let _ = decode_schema(&garbage);
        }
    }

    #[test]
    fn a_root_claiming_more_children_than_there_are_is_refused() {
        let bytes = [0x19, 0x1c, 0x55, 0x0a, 0x00, 0x16, 0x02, 0x00]; // root with 5 children, rows 1
        assert!(decode_schema(&bytes).is_err());
    }
}
