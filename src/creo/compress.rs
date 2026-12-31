//! Unix compress, 16-bit dictionary without block resets. Only for indexed
//! Creo 6 main JPEGs, not arbitrary sections with the same three-byte prefix.

pub(super) fn expand(stored: &[u8], size: usize) -> Option<Vec<u8>> {
    let data = stored.strip_prefix(&[0x1f, 0x9d, 0x10])?;
    if !(1..=512 * 1024).contains(&size) {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let mut starts = Vec::new();
    let (mut width, mut bit, mut group) = (9, 0usize, 0);
    let set = |i: usize| (data[i / 8] >> (i % 8)) & 1 != 0;
    while out.len() < size {
        // The first code doesn't add a dictionary entry. When the next
        // index won't fit, finish the old group of eight codes with zeros.
        if width < 16 && starts.len() + 255 == 1 << width {
            let end = group + (bit - group).next_multiple_of(8 * width);
            if end > data.len() * 8 || (bit..end).any(set) {
                return None;
            }
            bit = end;
            group = end;
            width += 1;
        }
        if bit + width > data.len() * 8 {
            return None;
        }
        let mut code = 0usize;
        for i in 0..width {
            code |= usize::from(set(bit + i)) << i;
        }
        bit += width;
        if starts.len() <= 65536 - 256 {
            starts.push(out.len());
        }
        if code < 256 {
            out.push(code as u8);
        } else {
            // Entry i is phrase i followed by the first byte of phrase
            // i+1. For a reference to the entry being built, that byte
            // becomes available as soon as the preceding phrase is copied.
            let i = code - 256;
            let &end = starts.get(i + 1)?;
            let start = starts[i];
            if end - start >= size - out.len() {
                return None;
            }
            out.extend_from_within(start..end);
            out.push(out[end]);
        }
    }
    (bit.div_ceil(8) == data.len() && !(bit..data.len() * 8).any(set)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_can_refer_to_the_entry_being_built_but_not_a_future_one() {
        // Codes 'a', 'b', 256 ("ab"), 258 ("aba").
        let data = [31, 157, 16, 97, 196, 0, 20, 8];
        assert_eq!(expand(&data, 7).unwrap(), b"abababa");
        for size in [0, 6, 8, 512 * 1024 + 1, usize::MAX] {
            assert!(expand(&data, size).is_none());
        }
        assert!(expand(&[31, 157, 16, 0, 1], 2).is_none());
        assert!(expand(&[31, 157, 16, 65, 2, 2], 3).is_none());
    }

    #[test]
    fn width_change_requires_the_whole_padded_group() {
        // 257 literal zeros, 63 padding bits, then ten-bit code 512.
        let mut data = vec![31, 157, 16];
        data.resize(3 + 33 * 9, 0);
        data.extend([0, 2]);
        assert_eq!(expand(&data, 259).unwrap(), [0; 259]);
        for bit in 257 * 9..33 * 9 * 8 {
            let mut bad = data.clone();
            bad[3 + bit / 8] |= 1 << (bit % 8);
            assert!(expand(&bad, 259).is_none());
        }
        for end in 0..data.len() {
            assert!(expand(&data[..end], 259).is_none());
        }
    }
}
