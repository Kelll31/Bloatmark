//! The list of allocation tables of a compound file. The parser reads every
//! table that the list names, so a repeated one would take memory each time.
use super::read::{ReadError, damaged};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek, SeekFrom},
};

const HEADER: usize = 512;
const TABLES_AT: usize = 44;
const NEXT_AT: usize = 68;
const LIST_AT: usize = 76;
const LISTED_IN_HEADER: usize = 109;
/// Larger numbers of sectors have special meanings.
const LAST_SECTOR: u32 = 0xFFFF_FFFA;
const END: u32 = 0xFFFF_FFFE;
const FREE: u32 = 0xFFFF_FFFF;

fn numbers(bytes: &[u8]) -> impl Iterator<Item = u32> {
    let numbers = bytes.as_chunks::<4>().0.iter();
    numbers.map(|four| u32::from_le_bytes(*four))
}

/// Refuses a list that names an allocation table twice.
pub(super) fn check(mut file: &File) -> Result<(), ReadError> {
    let mut header = [0; HEADER];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut header).map_err(damaged)?;
    let size = match header[26] {
        3 => 512,
        4 => 4096,
        _ => return Err(damaged("unknown version of the compound file")),
    };
    let mut listed: Vec<_> = numbers(&header[LIST_AT..]).collect();
    let at = |place: usize| numbers(&header[place..]).next().unwrap_or(FREE);
    let mut next = at(NEXT_AT);
    let mut seen = HashSet::new();
    let mut sector = vec![0; size];
    while next != END && next != FREE {
        if next > LAST_SECTOR || !seen.insert(next) {
            return Err(damaged("the list of allocation tables is broken"));
        }
        file.seek(SeekFrom::Start((u64::from(next) + 1) * size as u64))?;
        file.read_exact(&mut sector).map_err(damaged)?;
        listed.extend(numbers(&sector));
        // The last number is the place of the next part.
        next = listed.pop().unwrap_or(END);
    }
    // Some programs fill the rest of the list with zeros. The parser drops
    // them in the same way.
    let tables = at(TABLES_AT) as usize;
    while listed.len() > LISTED_IN_HEADER.max(tables) && listed.last() == Some(&0) {
        listed.pop();
    }
    while listed.last() == Some(&FREE) {
        listed.pop();
    }
    let mut named = HashSet::new();
    match listed.into_iter().all(|table| named.insert(table)) {
        true => Ok(()),
        false => Err(damaged("an allocation table is listed twice")),
    }
}
