use super::nop_matcher;

const BUILTIN_CS_HEX: &[&[u8; 64]] = &[
    b"c5ef51b472aac33fe3ec4975c03e35612fb56112a5e2abb2049badd5d79032c9",
    b"ab269215acf8f8a50624774ae521b4d36783db20db458d49047ae89895f057c2",
    b"699cf60949632ae59bffb74d5bfe3ce666c36b5e7e085dbf1bc225a353558e22",
    b"d5e5f010c36bf90003e65d75eec8a18e30d15adc73075a19aaf29edc9340ab8b",
    b"064e39c0ece9b3e100b14bcc0ad70594d275da546beacc8cb2706e9cdbafef4f",
    b"415f8425043bc7d46876980cc4ad6b2385f092a8e831a8863f74fdd8ce74b6c8",
];

const BUILTIN_PS_HEX: &[&[u8; 64]] = &[
    b"ccdf029fd3ac5b92be1cfb74ba1256223d550abcc53ee9f4323c80500d7e62a3",
    b"24b1bbade064d9a0b767e1e89f5237f6d3c4e1362383fa4878abe330074dedf1",
    b"7521a81d5a2d7c49f69ae15a06842a2ca681b0cd173f3b3a9cffcde2b4d627a3",
    b"e11f43cf2a616d4acf16c758a163fa3aa3fa3a0e531a7d898bb7851166863851",
    b"9f9e4c796c6e650161c3e988d59a7967dec11e2a3e5124c250d7aa3dde1a8703",
    b"50d905a677742c3a61cab1823f22cd3b7f828dd2902f341f32cde1da1ed796ba",
    b"9fba516a292ea4e656a9c39fd0d51066bb7f165445ab54c1d7682a0d4625c6e9",
];

pub const BUILTIN_CS_COUNT: usize = BUILTIN_CS_HEX.len();
pub const BUILTIN_PS_COUNT: usize = BUILTIN_PS_HEX.len();

const MAX_BUILTIN_PER_STAGE: usize = if BUILTIN_CS_COUNT > BUILTIN_PS_COUNT {
    BUILTIN_CS_COUNT
} else {
    BUILTIN_PS_COUNT
};

pub const MAX_COMBINED_NOP_HASHES: usize =
    nop_matcher::MAX_EXTERNAL_NOP_HASHES + MAX_BUILTIN_PER_STAGE;

const fn hex_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => panic!("invalid hex digit in sha256"),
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

const fn decode_list<const N: usize>(values: &[&[u8; 64]]) -> [[u8; 32]; N] {
    if values.len() != N {
        panic!("builtin hash count mismatch");
    }
    let mut output = [[0u8; 32]; N];
    let mut index = 0;
    while index < N {
        output[index] = decode_sha256(values[index]);
        index += 1;
    }
    output
}

const fn hashes_equal(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut index = 0;
    while index < 32 {
        if a[index] != b[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn assert_valid_list(list: &[[u8; 32]]) {
    let zero = [0u8; 32];
    let mut i = 0;
    while i < list.len() {
        if hashes_equal(&list[i], &zero) {
            panic!("zero sha256 in builtin list");
        }
        let mut j = i + 1;
        while j < list.len() {
            if hashes_equal(&list[i], &list[j]) {
                panic!("duplicate sha256 in builtin list");
            }
            j += 1;
        }
        i += 1;
    }
}

const fn assert_disjoint(a: &[[u8; 32]], b: &[[u8; 32]]) {
    let mut i = 0;
    while i < a.len() {
        let mut j = 0;
        while j < b.len() {
            if hashes_equal(&a[i], &b[j]) {
                panic!("sha256 duplicated across CS and PS builtin lists");
            }
            j += 1;
        }
        i += 1;
    }
}

pub const BUILTIN_CS: [[u8; 32]; BUILTIN_CS_COUNT] =
    decode_list::<BUILTIN_CS_COUNT>(BUILTIN_CS_HEX);
pub const BUILTIN_PS: [[u8; 32]; BUILTIN_PS_COUNT] =
    decode_list::<BUILTIN_PS_COUNT>(BUILTIN_PS_HEX);

const _: () = {
    assert_valid_list(&BUILTIN_CS);
    assert_valid_list(&BUILTIN_PS);
    assert_disjoint(&BUILTIN_CS, &BUILTIN_PS);
};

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
        debug_assert!(
            builtins.len() <= MAX_BUILTIN_PER_STAGE,
            "builtins slice exceeds MAX_BUILTIN_PER_STAGE"
        );
        for hash in builtins {
            if nop_matcher::append_unique(hash, output, &mut total).is_some() {
                builtin_count += 1;
            }
        }
    }

    let (external_count, invalid) =
        nop_matcher::parse_nop_list_bytes(external_bytes, external_scratch);
    for hash in &external_scratch[..external_count] {
        let _ = nop_matcher::append_unique(hash, output, &mut total);
    }
    (total, builtin_count, invalid)
}
