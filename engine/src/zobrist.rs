//! Zobrist hashing keys, generated at compile time from a fixed seed
//! (SplitMix64), so hashes are reproducible between native and WASM builds.

pub struct Zobrist {
    pub piece: [[u64; 64]; 13],
    pub side: u64,
    pub castle: [u64; 16],
    pub ep: [u64; 8],
}

const fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

const fn build() -> Zobrist {
    let mut s: u64 = 0x4845_544D_414E_2024; // "HETMAN"
    let mut z = Zobrist {
        piece: [[0; 64]; 13],
        side: 0,
        castle: [0; 16],
        ep: [0; 8],
    };
    let mut p = 1;
    while p < 13 {
        let mut q = 0;
        while q < 64 {
            z.piece[p][q] = splitmix(&mut s);
            q += 1;
        }
        p += 1;
    }
    z.side = splitmix(&mut s);
    let mut i = 0;
    while i < 16 {
        z.castle[i] = splitmix(&mut s);
        i += 1;
    }
    let mut i = 0;
    while i < 8 {
        z.ep[i] = splitmix(&mut s);
        i += 1;
    }
    z
}

pub static ZOB: Zobrist = build();
