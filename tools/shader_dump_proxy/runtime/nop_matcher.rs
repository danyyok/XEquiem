#![allow(dead_code)]

pub const MAX_EXTERNAL_NOP_HASHES: usize = 512;

#[derive(Clone, Copy)]
pub struct ConfigValues {
    pub cs_path: [u8; 260],
    pub cs_len: usize,
    pub ps_path: [u8; 260],
    pub ps_len: usize,
    pub draw_mat_mode4: bool,
}

impl ConfigValues {
    pub fn defaults() -> Self {
        let mut values = Self {
            cs_path: [0; 260],
            cs_len: 10,
            ps_path: [0; 260],
            ps_len: 10,
            draw_mat_mode4: false,
        };
        values.cs_path[..10].copy_from_slice(b"nop_cs.txt");
        values.ps_path[..10].copy_from_slice(b"nop_ps.txt");
        values
    }
}

fn trim_ascii_whitespace(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n')) {
        value = &value[1..];
    }
    while value.last().is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n')) {
        value = &value[..value.len() - 1];
    }
    value
}

fn eq_ignore_ascii_case(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn parse_bool_01(value: &[u8]) -> Option<bool> {
    match value {
        b"0" => Some(false),
        b"1" => Some(true),
        _ => None,
    }
}

pub fn parse_config_bytes(input: &[u8], values: &mut ConfigValues) {
    for (line_index, raw_line) in input.split(|&b| b == b'\n').enumerate() {
        let mut line = trim_ascii_whitespace(raw_line);
        if line_index == 0 && line.starts_with(&[0xef, 0xbb, 0xbf]) {
            line = trim_ascii_whitespace(&line[3..]);
        }
        if line.is_empty() || matches!(line[0], b';' | b'#' | b'[') {
            continue;
        }
        let Some(eq) = line.iter().position(|&b| b == b'=') else { continue; };
        let key = trim_ascii_whitespace(&line[..eq]);
        let value = trim_ascii_whitespace(&line[eq + 1..]);
        if eq_ignore_ascii_case(key, b"nop_cs_file") && !value.is_empty() && value.len() < values.cs_path.len() {
            values.cs_path = [0; 260];
            values.cs_path[..value.len()].copy_from_slice(value);
            values.cs_len = value.len();
        } else if eq_ignore_ascii_case(key, b"nop_ps_file") && !value.is_empty() && value.len() < values.ps_path.len() {
            values.ps_path = [0; 260];
            values.ps_path[..value.len()].copy_from_slice(value);
            values.ps_len = value.len();
        } else if eq_ignore_ascii_case(key, b"draw_mat_mode4") {
            if let Some(enabled) = parse_bool_01(value) {
                values.draw_mat_mode4 = enabled;
            }
        }
    }
}

fn parse_hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

pub fn parse_sha256_line(line: &[u8]) -> Option<[u8; 32]> {
    if line.len() != 64 {
        return None;
    }
    let mut hash = [0u8; 32];
    for index in 0..32 {
        hash[index] = (parse_hex_nibble(line[index * 2])? << 4)
            | parse_hex_nibble(line[index * 2 + 1])?;
    }
    Some(hash)
}

pub fn parse_nop_list_bytes(input: &[u8], output: &mut [[u8; 32]]) -> (usize, usize) {
    let mut count = 0usize;
    let mut invalid = 0usize;
    for (line_index, raw_line) in input.split(|&b| b == b'\n').enumerate() {
        let mut line = trim_ascii_whitespace(raw_line);
        if line_index == 0 && line.starts_with(&[0xef, 0xbb, 0xbf]) {
            line = trim_ascii_whitespace(&line[3..]);
        }
        if line.is_empty() || line.starts_with(b"#") || line.starts_with(b";") || line.starts_with(b"//") {
            continue;
        }
        if let Some(comment) = line.iter().position(|&b| b == b'#') {
            line = trim_ascii_whitespace(&line[..comment]);
        }
        if line.is_empty() {
            continue;
        }
        let Some(hash) = parse_sha256_line(line) else {
            invalid += 1;
            continue;
        };
        if output[..count].iter().any(|existing| *existing == hash) {
            continue;
        }
        if count >= output.len() {
            invalid += 1;
            continue;
        }
        output[count] = hash;
        count += 1;
    }
    (count, invalid)
}

pub fn contains(hash: &[u8; 32], entries: &[[u8; 32]], count: usize) -> bool {
    entries[..count.min(entries.len())].iter().any(|entry| entry == hash)
}

pub fn find_index(hash: &[u8; 32], entries: &[[u8; 32]]) -> Option<usize> {
    entries.iter().position(|entry| entry == hash)
}

pub fn append_unique(hash: &[u8; 32], entries: &mut [[u8; 32]], count: &mut usize) -> Option<usize> {
    if let Some(index) = find_index(hash, &entries[..(*count).min(entries.len())]) {
        return Some(index);
    }
    if *count >= entries.len() {
        return None;
    }
    let index = *count;
    entries[index] = *hash;
    *count += 1;
    Some(index)
}

pub fn sha256(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
    ];
    let mut state = [0x6a09e667u32,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut chunks = input.chunks_exact(64);
    for chunk in &mut chunks {
        let block: &[u8; 64] = chunk.try_into().unwrap_or(&[0u8; 64]);
        sha256_compress(&mut state, block, &K);
    }
    let remainder = chunks.remainder();
    let bit_length = (input.len() as u64).wrapping_mul(8);
    let mut tail = [0u8; 128];
    tail[..remainder.len()].copy_from_slice(remainder);
    tail[remainder.len()] = 0x80;
    let final_len = if remainder.len() < 56 { 64 } else { 128 };
    tail[final_len - 8..final_len].copy_from_slice(&bit_length.to_be_bytes());
    for chunk in tail[..final_len].chunks_exact(64) {
        let block: &[u8; 64] = chunk.try_into().unwrap_or(&[0u8; 64]);
        sha256_compress(&mut state, block, &K);
    }
    let mut result = [0u8; 32];
    for index in 0..8 {
        result[index * 4..index * 4 + 4].copy_from_slice(&state[index].to_be_bytes());
    }
    result
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64], k: &[u32; 64]) {
    let mut words = [0u32; 64];
    for index in 0..16 {
        let offset = index * 4;
        words[index] = u32::from_be_bytes([block[offset], block[offset + 1], block[offset + 2], block[offset + 3]]);
    }
    for index in 16..64 {
        let x = words[index - 15];
        let y = words[index - 2];
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        words[index] = words[index - 16].wrapping_add(s0).wrapping_add(words[index - 7]).wrapping_add(s1);
    }
    let mut a=state[0]; let mut b=state[1]; let mut c=state[2]; let mut d=state[3];
    let mut e=state[4]; let mut f=state[5]; let mut g=state[6]; let mut h=state[7];
    for index in 0..64 {
        let s1=e.rotate_right(6)^e.rotate_right(11)^e.rotate_right(25);
        let ch=(e&f)^(!e&g);
        let t1=h.wrapping_add(s1).wrapping_add(ch).wrapping_add(k[index]).wrapping_add(words[index]);
        let s0=a.rotate_right(2)^a.rotate_right(13)^a.rotate_right(22);
        let maj=(a&b)^(a&c)^(b&c);
        let t2=s0.wrapping_add(maj);
        h=g; g=f; f=e; e=d.wrapping_add(t1); d=c; c=b; b=a; a=t1.wrapping_add(t2);
    }
    state[0]=state[0].wrapping_add(a); state[1]=state[1].wrapping_add(b);
    state[2]=state[2].wrapping_add(c); state[3]=state[3].wrapping_add(d);
    state[4]=state[4].wrapping_add(e); state[5]=state[5].wrapping_add(f);
    state[6]=state[6].wrapping_add(g); state[7]=state[7].wrapping_add(h);
}
