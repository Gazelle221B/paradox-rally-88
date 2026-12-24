//! PR88PAK version 1, derived from Yoibi's optional asset container.
//!
//! Header (28 bytes, little endian): magic PR88PAK followed by NUL, version u16,
//! flags u16, count u32, salt u32, table byte length u32, CRC32 of uncovered table.
//! Each table row has a u8 name length, lowercase ASCII name, then four u32s:
//! payload offset, deflated length, original length and CRC32 of original bytes.
//! The table uses covering stream 0 and payload i uses stream i+1, as in Yoibi.
//! Covering is an openly reversible presentation format, with no security claim.
//! Names permit lowercase ASCII letters, digits and ._/- without empty or dot
//! components. Payloads are contiguous in table order. Parsing checks metadata,
//! reading expands a single item with its declared length as the allocation limit.
pub mod art;
pub mod buddy;
use std::collections::HashSet;

pub const MAGIC: &[u8; 8] = b"PR88PAK\0";
pub const VERSION: u16 = 1;
const HEADER: usize = 28;
/// Far more than a game needs, far less than would hurt to reserve.
pub const MOST_ENTRIES: usize = 4096;
pub const LONGEST_NAME: usize = 200;
pub const HEAVIEST: usize = 48 << 20;
/// Maximum sum of expanded item sizes in one pak.
pub const MOST_EXPANDED: usize = 256 << 20;

/// One named file inside a pak.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    offset: usize,
    len: usize,
    packed: usize,
    sum: u32,
    stream: u32,
}
impl Entry {
    /// Bytes of the unmasked file.
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// A parsed pak that borrows its bytes. Entries are unmasked one at a time with [`Pak::read`].
#[derive(Debug)]
pub struct Pak<'a> {
    payload: &'a [u8],
    salt: u32,
    entries: Vec<Entry>,
}

/// CRC32 of bytes before compression or covering.
pub fn sum(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// XORs `bytes` with keystream `stream` of `salt`, from its start. Applying it twice gives back
/// the original.
pub fn mask(bytes: &mut [u8], salt: u32, stream: u32) {
    let seed = mix(salt ^ 0x594f_4942 ^ stream.wrapping_mul(0x85eb_ca6b));
    for (n, chunk) in bytes.chunks_mut(4).enumerate() {
        let word = mix(seed.wrapping_add((n as u32).wrapping_mul(0x9e37_79b9))).to_le_bytes();
        for (b, k) in chunk.iter_mut().zip(word) {
            *b ^= k;
        }
    }
}

fn fit_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._/-".contains(&b))
        && !name.starts_with('/')
        && !name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

impl<'a> Pak<'a> {
    /// Checks the header and the table. Payloads are checked when they are read.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        const CUT: &str = "the pak is cut short";
        if bytes.len() > HEAVIEST {
            return Err(format!("{} bytes is too large for a pak", bytes.len()));
        }
        if bytes.get(..8) != Some(MAGIC.as_slice()) {
            return Err("not a PR88 pak".into());
        }
        let head = bytes.get(..HEADER).ok_or(CUT)?;
        let version = u16::from_le_bytes([head[8], head[9]]);
        if version != VERSION {
            return Err(format!("pak version {version}, this game reads {VERSION}"));
        }
        if head[10..12] != [0, 0] {
            return Err("unsupported pak flags".into());
        }
        let count = word(head, 12).ok_or(CUT)? as usize;
        let salt = word(head, 16).ok_or(CUT)?;
        let table_len = word(head, 20).ok_or(CUT)? as usize;
        let table_sum = word(head, 24).ok_or(CUT)?;
        if count > MOST_ENTRIES {
            return Err(format!("{count} entries, the limit is {MOST_ENTRIES}"));
        }
        if table_len > count * (1 + LONGEST_NAME + 16) {
            return Err("the pak table is larger than its entries".into());
        }
        let mut table = bytes.get(HEADER..HEADER + table_len).ok_or(CUT)?.to_vec();
        mask(&mut table, salt, 0);
        if sum(&table) != table_sum {
            return Err("the pak table is damaged".into());
        }
        let payload = &bytes[HEADER + table_len..];
        let (mut at, mut entries, mut names) = (0, Vec::with_capacity(count), HashSet::new());
        let (mut next, mut expanded) = (0usize, 0usize);
        const BROKEN: &str = "the pak table is broken";
        for stream in 1..=count as u32 {
            let length = *table.get(at).ok_or(BROKEN)? as usize;
            let name = table.get(at + 1..at + 1 + length).ok_or(BROKEN)?;
            let name = std::str::from_utf8(name).map_err(|_| BROKEN)?;
            at += 1 + length;
            let offset = word(&table, at).ok_or(BROKEN)? as usize;
            let packed = word(&table, at + 4).ok_or(BROKEN)? as usize;
            let len = word(&table, at + 8).ok_or(BROKEN)? as usize;
            let entry_sum = word(&table, at + 12).ok_or(BROKEN)?;
            at += 16;
            if !fit_name(name) {
                return Err(format!("unfit entry name {name:?}"));
            }
            if !names.insert(name) {
                return Err(format!("{name} appears twice"));
            }
            if offset != next || len > HEAVIEST {
                return Err(format!("{name} has an invalid range"));
            }
            expanded = expanded.checked_add(len).ok_or(BROKEN)?;
            if expanded > MOST_EXPANDED {
                return Err("expanded pak exceeds its budget".into());
            }
            if offset
                .checked_add(packed)
                .is_none_or(|end| end > payload.len())
            {
                return Err(format!("{name} lies outside the pak"));
            }
            next = offset + packed;
            entries.push(Entry {
                name: name.to_owned(),
                offset,
                len,
                packed,
                sum: entry_sum,
                stream,
            });
        }
        if at != table.len() || next != payload.len() {
            return Err(BROKEN.into());
        }
        Ok(Self {
            payload,
            salt,
            entries,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// Unmasks one entry and checks it.
    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        if !self.entries.contains(entry) {
            return Err("entry belongs to another pak".into());
        }
        let mut bytes = self.payload[entry.offset..entry.offset + entry.packed].to_vec();
        mask(&mut bytes, self.salt, entry.stream);
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, entry.len)
            .map_err(|_| format!("{} cannot be expanded within its length", entry.name))?;
        if bytes.len() != entry.len || sum(&bytes) != entry.sum {
            return Err(format!("{} is damaged", entry.name));
        }
        Ok(bytes)
    }
}

/// Writes a pak. The game never needs this; it is here so that the format has one definition that
/// tests can hold the private builder to.
pub fn build(files: &[(&str, &[u8])], salt: u32) -> Result<Vec<u8>, String> {
    if files.len() > MOST_ENTRIES {
        return Err("too many entries".into());
    }
    let (mut table, mut payload) = (Vec::new(), Vec::new());
    let mut names = HashSet::new();
    let mut expanded = 0usize;
    for (stream, (name, bytes)) in (1u32..).zip(files) {
        if !fit_name(name) || !names.insert(*name) {
            return Err(format!("unfit or repeated name {name:?}"));
        }
        expanded = expanded
            .checked_add(bytes.len())
            .ok_or("expanded pak too large")?;
        if bytes.len() > HEAVIEST || expanded > MOST_EXPANDED {
            return Err("expanded pak too large".into());
        }
        let compressed = miniz_oxide::deflate::compress_to_vec(bytes, 6);
        table.push(name.len() as u8);
        table.extend_from_slice(name.as_bytes());
        table.extend((payload.len() as u32).to_le_bytes());
        table.extend((compressed.len() as u32).to_le_bytes());
        table.extend((bytes.len() as u32).to_le_bytes());
        table.extend(sum(bytes).to_le_bytes());
        let from = payload.len();
        payload.extend_from_slice(&compressed);
        mask(&mut payload[from..], salt, stream);
        if HEADER + table.len() + payload.len() > HEAVIEST {
            return Err("the pak would be too large".into());
        }
    }
    let mut out = MAGIC.to_vec();
    out.extend(VERSION.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend((files.len() as u32).to_le_bytes());
    out.extend(salt.to_le_bytes());
    out.extend((table.len() as u32).to_le_bytes());
    out.extend(sum(&table).to_le_bytes());
    mask(&mut table, salt, 0);
    out.extend(table);
    out.extend(payload);
    if out.len() > HEAVIEST {
        return Err("the pak would be too large".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let text = b"PR88 sample data ".repeat(100);
        build(
            &[
                ("song.json", b"{}"),
                ("other/data.bin", &text),
                ("empty", b""),
            ],
            42,
        )
        .unwrap()
    }

    fn rewrite_table(bytes: &mut [u8], edit: impl FnOnce(&mut [u8])) {
        let length = word(bytes, 20).unwrap() as usize;
        let salt = word(bytes, 16).unwrap();
        let table = &mut bytes[HEADER..HEADER + length];
        mask(table, salt, 0);
        edit(table);
        let crc = sum(table);
        mask(table, salt, 0);
        bytes[24..28].copy_from_slice(&crc.to_le_bytes());
    }

    fn checked(bytes: &[u8]) -> Result<(), String> {
        let pak = Pak::parse(bytes)?;
        for item in pak.entries() {
            pak.read(item)?;
        }
        Ok(())
    }

    #[test]
    fn roundtrip_empty_and_compressible_binary_items() {
        let bytes = sample();
        let pak = Pak::parse(&bytes).unwrap();
        assert_eq!(pak.entries().len(), 3);
        assert_eq!(pak.read(pak.find("song.json").unwrap()).unwrap(), b"{}");
        assert_eq!(
            pak.read(pak.find("other/data.bin").unwrap()).unwrap(),
            b"PR88 sample data ".repeat(100)
        );
        let empty = pak.find("empty").unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert_eq!(pak.read(empty).unwrap(), []);
        assert!(pak.find("absent").is_none());
        assert!(bytes.len() < 300);
        assert!(
            Pak::parse(&build(&[], 3).unwrap())
                .unwrap()
                .entries()
                .is_empty()
        );
    }

    #[test]
    fn crc_is_standard_and_output_is_deterministic() {
        assert_eq!(sum(b"123456789"), 0xcbf4_3926);
        assert_eq!(sample(), sample());
        let bytes = sample();
        assert!(!bytes.windows(9).any(|w| w == b"song.json"));
        let mut raw = vec![0, 1, 2, 255, 4];
        mask(&mut raw, 88, 1);
        mask(&mut raw, 88, 1);
        assert_eq!(raw, [0, 1, 2, 255, 4]);
    }

    #[test]
    fn unknown_versions_and_flags_are_refused_before_table() {
        let mut bytes = sample();
        bytes[8..10].copy_from_slice(&2u16.to_le_bytes());
        bytes.truncate(HEADER);
        assert_eq!(
            Pak::parse(&bytes).unwrap_err(),
            "pak version 2, this game reads 1"
        );
        let mut bytes = sample();
        bytes[10] = 1;
        assert!(Pak::parse(&bytes).unwrap_err().contains("flags"));
    }

    #[test]
    fn names_and_entry_counts_are_bounded() {
        for name in [
            "", "../a", "a/../b", "/a", "a//b", "a/.", "ABC", "a\\b", "é",
        ] {
            assert!(build(&[(name, b"")], 1).is_err(), "{name}");
        }
        assert!(build(&[("a", b""), ("a", b"")], 1).is_err());
        assert!(build(&[(&"a".repeat(LONGEST_NAME + 1), b"")], 1).is_err());
        assert!(build(&vec![("a", &b""[..]); MOST_ENTRIES + 1], 1).is_err());
        let mut bytes = sample();
        bytes[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Pak::parse(&bytes).unwrap_err().contains("limit"));
    }

    #[test]
    fn ranges_original_lengths_and_crcs_are_checked() {
        // First name is nine bytes, so its offset is at 10 in the table.
        for (position, value) in [(10, 1u32), (14, u32::MAX), (18, u32::MAX)] {
            let mut bytes = sample();
            rewrite_table(&mut bytes, |t| {
                t[position..position + 4].copy_from_slice(&value.to_le_bytes())
            });
            assert!(Pak::parse(&bytes).is_err());
        }
        let mut bytes = sample();
        rewrite_table(&mut bytes, |t| t[22] ^= 1);
        let pak = Pak::parse(&bytes).unwrap();
        assert!(
            pak.read(pak.find("song.json").unwrap())
                .unwrap_err()
                .contains("damaged")
        );
        let mut bytes = sample();
        rewrite_table(&mut bytes, |t| {
            t[18..22].copy_from_slice(&1u32.to_le_bytes())
        });
        let pak = Pak::parse(&bytes).unwrap();
        assert!(pak.read(pak.find("song.json").unwrap()).is_err());
        let mut bytes = sample();
        bytes.push(0);
        assert!(Pak::parse(&bytes).is_err());
    }

    #[test]
    fn a_thousand_corruptions_have_repeatable_errors() {
        let good = sample();
        for i in 0..1000 {
            let mut bad = good.clone();
            match i % 4 {
                0 => bad.truncate((i / 4) % good.len()),
                1 => bad[24 + (i / 4) % 4] ^= 1 << ((i / 16) % 8),
                2 => rewrite_table(&mut bad, |t| {
                    t[18..22].copy_from_slice(&u32::MAX.to_le_bytes())
                }),
                _ => rewrite_table(&mut bad, |t| t[22 + (i / 4) % 4] ^= 1 << ((i / 16) % 8)),
            }
            let first = checked(&bad).unwrap_err();
            assert_eq!(checked(&bad).unwrap_err(), first, "case {i}");
        }
    }

    #[test]
    fn hand_written_stored_deflate_fixture_uses_the_documented_fields() {
        let mut table = vec![1, b'x'];
        for word in [0u32, 8, 3, 0x3524_41c2] {
            table.extend(word.to_le_bytes());
        }
        let mut bytes = b"PR88PAK\0".to_vec();
        bytes.extend([1, 0, 0, 0]);
        for word in [1u32, 9, 18, sum(&table)] {
            bytes.extend(word.to_le_bytes());
        }
        mask(&mut table, 9, 0);
        bytes.extend(table);
        let mut payload = vec![1, 3, 0, 252, 255, b'a', b'b', b'c'];
        mask(&mut payload, 9, 1);
        bytes.extend(payload);
        let pak = Pak::parse(&bytes).unwrap();
        assert_eq!(pak.read(pak.find("x").unwrap()).unwrap(), b"abc");
    }

    #[test]
    fn expanded_item_and_total_budgets_are_checked_before_allocation() {
        let good = build(
            &[
                ("a", b"x"),
                ("b", b"x"),
                ("c", b"x"),
                ("d", b"x"),
                ("e", b"x"),
                ("f", b"x"),
            ],
            3,
        )
        .unwrap();
        let mut bad = good.clone();
        rewrite_table(&mut bad, |t| {
            for i in 0..6 {
                let at = i * 18 + 10;
                t[at..at + 4].copy_from_slice(&(HEAVIEST as u32).to_le_bytes());
            }
        });
        assert!(Pak::parse(&bad).unwrap_err().contains("budget"));
        let repeated = vec![0x43; 1024 * 1024];
        let mut compressed = build(&[("a", &repeated)], 3).unwrap();
        rewrite_table(&mut compressed, |t| {
            t[10..14].copy_from_slice(&16u32.to_le_bytes())
        });
        let pak = Pak::parse(&compressed).unwrap();
        assert!(
            pak.read(pak.find("a").unwrap())
                .unwrap_err()
                .contains("within its length")
        );
    }

    #[test]
    fn foreign_entry_cannot_index_another_pak() {
        let a = sample();
        let b = build(&[("x", b"x")], 8).unwrap();
        let pa = Pak::parse(&a).unwrap();
        let pb = Pak::parse(&b).unwrap();
        assert!(pb.read(pa.find("other/data.bin").unwrap()).is_err());
    }
}
