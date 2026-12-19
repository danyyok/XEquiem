use super::nop_matcher;

pub const MAX_COMBINED_NOP_HASHES: usize = nop_matcher::MAX_EXTERNAL_NOP_HASHES + 6;
pub const BUILTIN_CS_COUNT: usize = 6;
pub const BUILTIN_PS_COUNT: usize = 2;

const fn hex_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => 0,
    }
}

const fn decode_sha256(value: &[u8; 64]) -> [u8; 32] {
    let mut output = [0u8; 32];
    let mut index = 0;
    while index < 32 {
        output[index] = (hex_nibble(value[index * 2]) << 4) | hex_nibble(value[index * 2 + 1]);
        index += 1;
    }
    output
}

pub const BUILTIN_CS: [[u8; 32]; BUILTIN_CS_COUNT] = [
    decode_sha256(b"c5ef51b472aac33fe3ec4975c03e35612fb56112a5e2abb2049badd5d79032c9"),
    decode_sha256(b"ab269215acf8f8a50624774ae521b4d36783db20db458d49047ae89895f057c2"),
    decode_sha256(b"699cf60949632ae59bffb74d5bfe3ce666c36b5e7e085dbf1bc225a353558e22"),
    decode_sha256(b"d5e5f010c36bf90003e65d75eec8a18e30d15adc73075a19aaf29edc9340ab8b"),
    decode_sha256(b"064e39c0ece9b3e100b14bcc0ad70594d275da546beacc8cb2706e9cdbafef4f"),
    decode_sha256(b"415f8425043bc7d46876980cc4ad6b2385f092a8e831a8863f74fdd8ce74b6c8"),
];

pub const BUILTIN_PS: [[u8; 32]; BUILTIN_PS_COUNT] = [
    decode_sha256(b"ccdf029fd3ac5b92be1cfb74ba1256223d550abcc53ee9f4323c80500d7e62a3"),
    decode_sha256(b"24b1bbade064d9a0b767e1e89f5237f6d3c4e1362383fa4878abe330074dedf1"),
];

pub fn merge_list(
    external_bytes: &[u8],
    use_builtin: bool,
    builtins: &[[u8; 32]],
    external_scratch: &mut [[u8; 32]; nop_matcher::MAX_EXTERNAL_NOP_HASHES],
    output: &mut [[u8; 32]; MAX_COMBINED_NOP_HASHES],
) -> (usize, usize, usize) {
    for entry in output.iter_mut() {
        *entry = [0u8; 32];
    }
    for entry in external_scratch.iter_mut() {
        *entry = [0u8; 32];
    }
    let mut total = 0usize;
    let mut builtin_count = 0usize;
    if use_builtin {
        for hash in builtins {
            if nop_matcher::append_unique(hash, output, &mut total).is_some() {
                builtin_count += 1;
            }
        }
    }

    let (external_count, invalid) = nop_matcher::parse_nop_list_bytes(external_bytes, external_scratch);
    for hash in &external_scratch[..external_count] {
        let _ = nop_matcher::append_unique(hash, output, &mut total);
    }
    (total, builtin_count, invalid)
}
