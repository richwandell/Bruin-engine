//! Chrome records sound as MP4 and leaves out a field that the decoder insists
//! on (the SL config descriptor). It fits where the size before it is padded,
//! so nothing else in the file moves.

/// SL config: tag 6, one byte long, "as MP4 files have it".
const SL_CONFIG: [u8; 3] = [0x06, 0x01, 0x02];

pub fn repair(bytes: &mut [u8]) {
    let mut from = 0;
    while let Some(found) = bytes[from..].windows(4).position(|w| w == b"esds") {
        // After the name: a version and flags, then the stream descriptor.
        let start = from + found + 8;
        add_sl_config(bytes, start);
        from += found + 4;
    }
}

fn add_sl_config(bytes: &mut [u8], start: usize) {
    if bytes.get(start) != Some(&0x03) {
        return;
    }
    // A size is seven bits a byte, with the top bit set on all but the last.
    let (mut size, mut at) = (0usize, start + 1);
    loop {
        let Some(&byte) = bytes.get(at) else { return };
        size = size << 7 | usize::from(byte & 0x7f);
        at += 1;
        if byte & 0x80 == 0 || at - start > 4 {
            break;
        }
    }
    let padded = at - start - 1;
    let end = at + size;
    // One byte of size leaves room for the three of the field.
    if padded < 4 || size + SL_CONFIG.len() > 0x7f || end > bytes.len() || has_sl(&bytes[at..end]) {
        return;
    }
    bytes[start + 1] = (size + SL_CONFIG.len()) as u8;
    bytes.copy_within(at..end, start + 2);
    bytes[start + 2 + size..end].copy_from_slice(&SL_CONFIG);
}

/// Whether the descriptor already has one, after its id and flags.
fn has_sl(descriptor: &[u8]) -> bool {
    let mut at = 3;
    while at < descriptor.len() {
        let tag = descriptor[at];
        if tag == 0x06 {
            return true;
        }
        at += 1;
        let mut size = 0usize;
        while let Some(&byte) = descriptor.get(at) {
            size = size << 7 | usize::from(byte & 0x7f);
            at += 1;
            if byte & 0x80 == 0 {
                break;
            }
        }
        at += size;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Chrome writes it, with each size padded to four bytes.
    fn recorded() -> Vec<u8> {
        let mut bytes = b"\0\0\0\x2desds\0\0\0\0".to_vec();
        bytes.extend([0x03, 0x80, 0x80, 0x80, 0x1c, 0, 0, 0]);
        bytes.extend([0x04, 0x80, 0x80, 0x80, 0x14, 0x40, 0x15]);
        bytes.extend([0; 11]);
        bytes.extend([0x05, 0x80, 0x80, 0x80, 0x02, 0x11, 0x88]);
        bytes.extend(b"next");
        bytes
    }

    #[test]
    fn the_missing_field_is_added_in_place() {
        let mut bytes = recorded();
        repair(&mut bytes);
        assert_eq!(bytes.len(), recorded().len());
        // Tag, the new size, and the field at the end of the descriptor.
        assert_eq!(&bytes[12..14], &[0x03, 0x1f]);
        assert_eq!(&bytes[42..45], &SL_CONFIG);
        assert!(bytes.ends_with(b"next"));
        // A second pass finds nothing to do.
        let once = bytes.clone();
        repair(&mut bytes);
        assert_eq!(bytes, once);
    }

    #[test]
    fn other_files_are_left_alone() {
        let mut bytes = b"RIFF....WAVEesds".to_vec();
        let before = bytes.clone();
        repair(&mut bytes);
        assert_eq!(bytes, before);
    }
}
