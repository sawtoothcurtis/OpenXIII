//! Compressed packages (`Name.ext.uz`, as `ucc compress` writes them): signature, original name,
//! then FCodecFull: run lengths, Burrows-Wheeler, move to front, run lengths, Huffman, undone here
//! from last to first (Engine, codecs of FCodec.h). Where the original stops the game on
//! a damaged file (its checks), the file is refused.

use crate::netbits::BitReader;

/// Signature of a compressed package (0x162E, UDownload::DownloadDone).
const SIGNATURE: i32 = 5678;
/// MAX_BUFFER_SIZE + 1 of FCodecBWT.
const BWT_BLOCK_MAX: i32 = 0x40001;
/// Nodes of a Huffman tree over the 256 bytes.
const HUFFMAN_NODES_MAX: usize = 511;

/// Why a compressed file is not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UzError {
    /// Not a compressed package: "NetSize" in the original.
    Signature,
    /// Damaged data (a failed check in the original), or more than `limit` bytes.
    Damaged,
}

/// Content of a compressed package; no step may give more than `limit` bytes.
pub(crate) fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, UzError> {
    let signature = data.get(..4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if signature != Some(SIGNATURE) {
        return Err(UzError::Signature);
    }
    let body = &data[4..];
    let mut head = BitReader::new(body, body.len().min(2048) * 8);
    head.max_serialize = 1024;
    crate::net::read_fstring(&mut head);
    if head.error {
        return Err(UzError::Damaged);
    }
    decode(&body[head.pos / 8..], limit).ok_or(UzError::Damaged)
}

/// FCodecFull::Decode.
pub(crate) fn decode(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let data = huffman(data, limit)?;
    let data = run_lengths(&data, limit)?;
    let data = move_to_front(&data);
    let data = burrows_wheeler(&data)?;
    run_lengths(&data, limit)
}

/// A node of the Huffman tree: a byte, or the nodes of bits 0 and 1.
#[derive(Clone, Copy)]
enum Node {
    Leaf(u8),
    Branch([usize; 2]),
}

/// HuffmanNode::ReadTable: bit 1, two nodes; bit 0, a byte.
fn huffman_node(bits: &mut BitReader, nodes: &mut Vec<Node>) -> Option<usize> {
    if nodes.len() >= HUFFMAN_NODES_MAX || bits.at_end() {
        return None;
    }
    let at = nodes.len();
    nodes.push(Node::Leaf(0));
    nodes[at] = if bits.read_bit() {
        let zero = huffman_node(bits, nodes)?;
        Node::Branch([zero, huffman_node(bits, nodes)?])
    } else {
        Node::Leaf(bits.read_bytes(1)[0])
    };
    (!bits.error).then_some(at)
}

/// FCodecHuffman::Decode: number of bytes, tree, then the path of each byte.
pub(crate) fn huffman(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let total = i32::from_le_bytes(data.get(..4)?.try_into().ok()?).max(0) as usize;
    if total > limit {
        return None;
    }
    let data = &data[4..];
    let mut bits = BitReader::new(data, data.len() * 8);
    let mut nodes = Vec::new();
    let root = huffman_node(&mut bits, &mut nodes)?;
    let mut out = Vec::with_capacity(total);
    for _ in 0..total {
        if bits.at_end() {
            return None;
        }
        let mut at = root;
        out.push(loop {
            match nodes[at] {
                Node::Leaf(value) => break value,
                Node::Branch(next) => at = next[bits.read_bit() as usize],
            }
            if bits.error {
                return None;
            }
        });
    }
    Some(out)
}

/// FCodecRLE::Decode: five equal bytes are followed by the length of their run.
pub(crate) fn run_lengths(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    let (mut previous, mut count) = (0u8, 0);
    let mut input = data.iter().copied();
    while let Some(byte) = input.next() {
        out.push(byte);
        if byte != previous {
            (previous, count) = (byte, 1);
            continue;
        }
        count += 1;
        if count == 5 {
            let length = input.next().filter(|&c| c >= 2)?;
            out.resize(out.len() + length.saturating_sub(5) as usize, byte);
            count = 0;
        }
        if out.len() > limit {
            return None;
        }
    }
    (out.len() <= limit).then_some(out)
}

/// FCodecMTF::Decode.
pub(crate) fn move_to_front(data: &[u8]) -> Vec<u8> {
    let mut list: [u8; 256] = std::array::from_fn(|i| i as u8);
    data.iter()
        .map(|&rank| {
            let byte = list[rank as usize];
            list.copy_within(0..rank as usize, 1);
            list[0] = byte;
            byte
        })
        .collect()
}

/// FCodecBWT::Decode: blocks of a length, the first and last positions, then one byte
/// more than the length (the last position holds the end mark).
pub(crate) fn burrows_wheeler(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    let mut rest = data;
    let mut next = Vec::new();
    while !rest.is_empty() {
        let int = |k: usize| rest.get(4 * k..4 * k + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let (length, first, last) = (int(0)?, int(1)?, int(2)?);
        if !(0..=BWT_BLOCK_MAX).contains(&length) {
            return None;
        }
        let block = rest.get(12..12 + length as usize + 1)?;
        rest = &rest[12 + block.len()..];
        let symbol = |i: usize| if i as i32 == last { 256 } else { block[i] as usize };
        let mut start = [0usize; 258];
        for i in 0..block.len() {
            start[symbol(i) + 1] += 1;
        }
        for s in 0..257 {
            start[s + 1] += start[s];
        }
        next.clear();
        next.resize(block.len(), 0);
        for i in 0..block.len() {
            let place = &mut start[symbol(i)];
            next[*place] = i;
            *place += 1;
        }
        let mut at = usize::try_from(first).ok()?;
        for _ in 0..length {
            out.push(*block.get(at)?);
            at = next[at];
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_without_the_signature_is_refused() {
        assert_eq!(decompress(b"", 10), Err(UzError::Signature));
        assert_eq!(decompress(&[0xC1, 0x83, 0x2A, 0x9E, 0, 0], 10), Err(UzError::Signature));
    }

    #[test]
    fn damaged_data_is_refused() {
        // Announced sizes beyond the limit or the data, endless tree, positions outside the block.
        let mut endless = 10i32.to_le_bytes().to_vec();
        endless.extend([0xFF; 4096]);
        assert_eq!(huffman(&endless, 100), None);
        assert_eq!(huffman(&i32::MAX.to_le_bytes(), 100), None);
        assert_eq!(run_lengths(&[7, 7, 7, 7, 7], 100), None);
        assert_eq!(run_lengths(&[7, 7, 7, 7, 7, 255], 100), None);
        let block = |length: i32, first: i32, last: i32| [length.to_le_bytes(), first.to_le_bytes(), last.to_le_bytes()].concat();
        assert_eq!(burrows_wheeler(&block(5, 0, 0)), None);
        assert_eq!(burrows_wheeler(&block(-1, 0, 0)), None);
        assert_eq!(burrows_wheeler(&[block(1, 9, 0), vec![1, 2]].concat()), None);
        assert_eq!(burrows_wheeler(&[block(1, -1, 0), vec![1, 2]].concat()), None);
    }

    #[test]
    fn runs_are_restored() {
        assert_eq!(run_lengths(&[1, 1, 1, 1, 1, 9, 2], 100), Some([vec![1; 9], vec![2]].concat()));
        assert_eq!(run_lengths(&[0, 0, 0, 0, 0, 5, 0], 100), Some(vec![0; 6]));
    }
}
