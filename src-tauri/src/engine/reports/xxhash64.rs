const PRIME64_1: u64 = 11400714785074694791;
const PRIME64_2: u64 = 14029467366897019727;
const PRIME64_3: u64 = 1609587929392839161;
const PRIME64_4: u64 = 9650029242287828579;
const PRIME64_5: u64 = 2870177450012600261;

pub(super) struct XxHash64 {
    seed: u64,
    v1: u64,
    v2: u64,
    v3: u64,
    v4: u64,
    total_len: u64,
    mem: [u8; 32],
    memsize: usize,
}

impl XxHash64 {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            seed,
            v1: seed.wrapping_add(PRIME64_1).wrapping_add(PRIME64_2),
            v2: seed.wrapping_add(PRIME64_2),
            v3: seed,
            v4: seed.wrapping_sub(PRIME64_1),
            total_len: 0,
            mem: [0; 32],
            memsize: 0,
        }
    }

    pub(super) fn update(&mut self, mut input: &[u8]) {
        if input.is_empty() {
            return;
        }
        self.total_len = self.total_len.wrapping_add(input.len() as u64);
        if self.memsize + input.len() < 32 {
            self.mem[self.memsize..self.memsize + input.len()].copy_from_slice(input);
            self.memsize += input.len();
            return;
        }
        if self.memsize > 0 {
            let fill = 32 - self.memsize;
            self.mem[self.memsize..].copy_from_slice(&input[..fill]);
            let block = self.mem;
            self.process_block(&block);
            input = &input[fill..];
            self.memsize = 0;
        }
        let mut chunks = input.chunks_exact(32);
        for chunk in &mut chunks {
            self.process_block(chunk);
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            self.mem[..rest.len()].copy_from_slice(rest);
            self.memsize = rest.len();
        }
    }

    fn process_block(&mut self, block: &[u8]) {
        let mut lanes = block.chunks_exact(8);
        self.v1 = round(self.v1, read_u64(lanes.next().expect("32-byte block has four lanes")));
        self.v2 = round(self.v2, read_u64(lanes.next().expect("32-byte block has four lanes")));
        self.v3 = round(self.v3, read_u64(lanes.next().expect("32-byte block has four lanes")));
        self.v4 = round(self.v4, read_u64(lanes.next().expect("32-byte block has four lanes")));
    }

    pub(super) fn finish(&self) -> u64 {
        let mut hash = if self.total_len >= 32 {
            let mut hash = self.v1.rotate_left(1)
                .wrapping_add(self.v2.rotate_left(7))
                .wrapping_add(self.v3.rotate_left(12))
                .wrapping_add(self.v4.rotate_left(18));
            hash = merge_round(hash, self.v1);
            hash = merge_round(hash, self.v2);
            hash = merge_round(hash, self.v3);
            hash = merge_round(hash, self.v4);
            hash
        } else {
            self.seed.wrapping_add(PRIME64_5)
        };
        hash = hash.wrapping_add(self.total_len);
        let mut rest = &self.mem[..self.memsize];
        while rest.len() >= 8 {
            let k1 = round(0, read_u64(&rest[..8]));
            hash ^= k1;
            hash = hash.rotate_left(27).wrapping_mul(PRIME64_1).wrapping_add(PRIME64_4);
            rest = &rest[8..];
        }
        if rest.len() >= 4 {
            hash ^= u64::from(u32::from_le_bytes(rest[..4].try_into().expect("four bytes")))
                .wrapping_mul(PRIME64_1);
            hash = hash.rotate_left(23).wrapping_mul(PRIME64_2).wrapping_add(PRIME64_3);
            rest = &rest[4..];
        }
        for &byte in rest {
            hash ^= u64::from(byte).wrapping_mul(PRIME64_5);
            hash = hash.rotate_left(11).wrapping_mul(PRIME64_1);
        }
        avalanche(hash)
    }

    #[cfg(test)]
    pub(super) fn hex_be(&self) -> String {
        format!("{:016x}", self.finish())
    }
}

fn read_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().expect("eight bytes"))
}

fn round(mut acc: u64, input: u64) -> u64 {
    acc = acc.wrapping_add(input.wrapping_mul(PRIME64_2));
    acc = acc.rotate_left(31);
    acc.wrapping_mul(PRIME64_1)
}

fn merge_round(mut acc: u64, value: u64) -> u64 {
    acc ^= round(0, value);
    acc.wrapping_mul(PRIME64_1).wrapping_add(PRIME64_4)
}

fn avalanche(mut hash: u64) -> u64 {
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(PRIME64_2);
    hash ^= hash >> 29;
    hash = hash.wrapping_mul(PRIME64_3);
    hash ^= hash >> 32;
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(input: &[u8]) -> u64 {
        let mut hasher = XxHash64::new(0);
        hasher.update(input);
        hasher.finish()
    }

    #[test]
    fn known_vectors_seed_zero() {
        assert_eq!(sum(b""), 0xef46_db37_51d8_e999);
        assert_eq!(sum(b"a"), 0xd24e_c4f1_a98c_6e5b);
        assert_eq!(sum(b"as"), 0x1c33_0fb2_d66b_e179);
        assert_eq!(sum(b"asd"), 0x631c_37ce_72a9_7393);
        assert_eq!(sum(b"asdf"), 0x4158_72f5_99ce_a71e);
        let s63 = b"Call me Ishmael. Some years ago--never mind how long precisely-";
        assert_eq!(s63.len(), 63);
        assert_eq!(sum(s63), 0x02a2_e854_70d6_fd96);
    }

    #[test]
    fn official_sanity_vectors_for_multiple_blocks() {
        let mut buffer = Vec::with_capacity(222);
        let mut byte_gen: u64 = 2_654_435_761;
        for _ in 0..222 {
            buffer.push((byte_gen >> 56) as u8);
            byte_gen = byte_gen.wrapping_mul(11_400_714_785_074_694_797);
        }
        assert_eq!(sum(&buffer[..1]), 0xE934_A84A_DB05_2768);
        assert_eq!(sum(&buffer[..4]), 0x9136_A0DC_A574_57EE);
        assert_eq!(sum(&buffer[..14]), 0x8282_DCC4_994E_35C8);
        assert_eq!(sum(&buffer), 0xB641_AE8C_B691_C174);
        let mut chunked = XxHash64::new(0);
        for chunk in buffer.chunks(17) {
            chunked.update(chunk);
        }
        assert_eq!(chunked.finish(), 0xB641_AE8C_B691_C174);
    }

    #[test]
    fn chunk_boundaries_match_one_shot() {
        let input: Vec<u8> = (0..193u32).map(|value| (value.wrapping_mul(37) & 0xff) as u8).collect();
        let expected = sum(&input);
        for chunk_size in [1usize, 2, 3, 4, 7, 8, 15, 16, 31, 32, 33, 63, 64, 65, 96, 193] {
            let mut hasher = XxHash64::new(0);
            for chunk in input.chunks(chunk_size) {
                hasher.update(chunk);
            }
            assert_eq!(hasher.finish(), expected, "chunk_size={chunk_size}");
        }
        for split in [0usize, 1, 7, 31, 32, 33, 64, 100, 128, 192, 193] {
            let mut combined = XxHash64::new(0);
            combined.update(&input[..split]);
            combined.update(&input[split..]);
            assert_eq!(combined.finish(), expected, "split={split}");
        }
        for split in [0usize, 1, 31, 32, 64, 192] {
            let mut combined = XxHash64::new(0);
            combined.update(&input[..split]);
            combined.update(&input[split..split + 1]);
            combined.update(&input[split + 1..]);
            assert_eq!(combined.finish(), expected, "three-way split={split}");
        }
    }

    #[test]
    fn big_endian_hex_is_sixteen_lowercase_digits() {
        let mut hasher = XxHash64::new(0);
        hasher.update(b"a");
        assert_eq!(hasher.hex_be(), "d24ec4f1a98c6e5b");
    }
}
