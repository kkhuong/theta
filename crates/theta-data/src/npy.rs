//! Minimal reader and writer for NumPy `.npy` files holding a two-dimensional
//! array of little-endian unsigned 32-bit integers.
//!
//! Layout (format version 1.0): the magic `\x93NUMPY`, two version bytes, a
//! little-endian u16 header length, an ASCII header such as
//! `{'descr': '<u4', 'fortran_order': False, 'shape': (14365, 3), }` padded
//! with spaces to a multiple of 64 bytes, then the values row by row.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;

const MAGIC: &[u8] = b"\x93NUMPY\x01\x00";

pub fn write(path: &str, values: &[u32], columns: usize) -> Result<(), Error> {
    let mut header = format!(
        "{{'descr': '<u4', 'fortran_order': False, 'shape': ({}, {columns}), }}",
        values.len() / columns
    );
    while !(MAGIC.len() + 2 + header.len() + 1).is_multiple_of(64) {
        header.push(' ');
    }
    header.push('\n');
    let mut bytes = Vec::with_capacity(MAGIC.len() + 2 + header.len() + values.len() * 4);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(header.len() as u16).to_le_bytes());
    bytes.extend_from_slice(header.as_bytes());
    for v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, bytes).context(path)?;
    println!(
        "wrote {path}: {} x {columns} counts",
        values.len() / columns
    );
    Ok(())
}

pub fn read(path: &str) -> Result<Vec<u32>, Error> {
    let bytes = std::fs::read(path).context(path)?;
    if bytes.len() < 10 || &bytes[..8] != MAGIC {
        return Err(err!("{path} is not a version 1.0 .npy file"));
    }
    let header_len = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    let header = String::from_utf8_lossy(bytes.get(10..10 + header_len).ok_or("truncated header")?)
        .to_string();
    if !header.contains("'<u4'") || !header.contains("'fortran_order': False") {
        return Err(err!(
            "{path}: expected little-endian u32 in row order, found {header}"
        ));
    }
    // The shape says how many values follow: a file cut short (an interrupted write) or with bytes after them used to
    // be read as whatever whole values were there.
    let shape = header
        .split_once("'shape':")
        .and_then(|(_, rest)| rest.trim_start().strip_prefix('('))
        .and_then(|rest| rest.split_once(')'))
        .map(|(dims, _)| {
            dims.split(',')
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>()
        })
        .and_then(Result::ok)
        .ok_or_else(|| err!("{path}: no shape in the header {header}"))?;
    let count = shape
        .iter()
        .try_fold(1usize, |n, &d| n.checked_mul(d))
        .ok_or_else(|| err!("{path}: shape too large"))?;
    let data = &bytes[10 + header_len..];
    if count.checked_mul(4) != Some(data.len()) {
        return Err(err!("{path}: the header announces {count} values ({shape:?}), the file holds {} bytes of them", data.len()));
    }
    Ok(data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let td = theta_runtime::tempdir::TempDir::new("npy");
        let path = td.file("t.npy");
        let path = path.as_str();
        let values: Vec<u32> = (0..14365 * 3).map(|i| i * 7919).collect();
        super::write(path, &values, 3).unwrap();
        assert_eq!(super::read(path).unwrap(), values);
        assert_eq!(std::fs::metadata(path).unwrap().len() % 4, 0);
    }

    /// A file cut short (or with extra bytes) was read as the whole values it still had: a count table with rows
    /// missing, without a word.
    #[test]
    fn a_file_that_does_not_match_its_shape_is_refused() {
        let td = theta_runtime::tempdir::TempDir::new("npy-short");
        let path = td.file("t.npy");
        let path = path.as_str();
        let values: Vec<u32> = (0..30).collect();
        super::write(path, &values, 3).unwrap();
        let bytes = std::fs::read(path).unwrap();
        for cut in [&bytes[..bytes.len() - 12], &bytes[..bytes.len() - 1]] {
            std::fs::write(path, cut).unwrap();
            assert!(super::read(path)
                .unwrap_err().to_string()
                .contains("announces 30 values"));
        }
        let mut longer = bytes.clone();
        longer.extend([0; 4]);
        std::fs::write(path, &longer).unwrap();
        assert!(super::read(path).is_err());
        std::fs::write(path, &bytes).unwrap();
        assert_eq!(super::read(path).unwrap(), values);
    }
}
