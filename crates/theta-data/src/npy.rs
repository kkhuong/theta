//! Minimal reader and writer for NumPy `.npy` files holding a two-dimensional
//! array of little-endian unsigned 32-bit integers.
//!
//! Layout (format version 1.0): the magic `\x93NUMPY`, two version bytes, a
//! little-endian u16 header length, an ASCII header such as
//! `{'descr': '<u4', 'fortran_order': False, 'shape': (14365, 3), }` padded
//! with spaces to a multiple of 64 bytes, then the values row by row.

const MAGIC: &[u8] = b"\x93NUMPY\x01\x00";

pub fn write(path: &str, values: &[u32], columns: usize) -> Result<(), String> {
    let mut header = format!("{{'descr': '<u4', 'fortran_order': False, 'shape': ({}, {columns}), }}", values.len() / columns);
    while (MAGIC.len() + 2 + header.len() + 1) % 64 != 0 {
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
    std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))?;
    println!("wrote {path}: {} x {columns} counts", values.len() / columns);
    Ok(())
}

pub fn read(path: &str) -> Result<Vec<u32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if bytes.len() < 10 || &bytes[..8] != MAGIC {
        return Err(format!("{path} is not a version 1.0 .npy file"));
    }
    let header_len = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    let header = String::from_utf8_lossy(bytes.get(10..10 + header_len).ok_or("truncated header")?).to_string();
    if !header.contains("'<u4'") || !header.contains("'fortran_order': False") {
        return Err(format!("{path}: expected little-endian u32 in row order, found {header}"));
    }
    Ok(bytes[10 + header_len..].chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let path = std::env::temp_dir().join(format!("theta-data-test-{}.npy", std::process::id()));
        let path = path.to_str().unwrap();
        let values: Vec<u32> = (0..14365 * 3).map(|i| i * 7919).collect();
        super::write(path, &values, 3).unwrap();
        assert_eq!(super::read(path).unwrap(), values);
        assert_eq!(std::fs::metadata(path).unwrap().len() % 4, 0);
        std::fs::remove_file(path).unwrap();
    }
}
