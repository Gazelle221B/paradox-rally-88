//! 乱数。整数だけで動き、同じ種からは、いつまでも同じ列が出る。
//! 外の crate を使わない理由は `docs/tech/simulation.md` の「乱数とデイリー・カオス」にある。

/// xoshiro256**。種は SplitMix64 で広げる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: [u64; 4],
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut at = seed;
        Self {
            state: std::array::from_fn(|_| split_mix(&mut at)),
        }
    }

    /// 用途ごとの列。ほかの用途で何回引いても、この列は変わらない。
    pub fn stream(seed: u64, purpose: &str) -> Self {
        // FNV-1a。
        let name = purpose.bytes().fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
        });
        Self::new(seed ^ name)
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let out = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// 0 以上 `count` 未満の整数。どれも同じ割合で出る。`count` は 1 以上。
    pub fn below(&mut self, count: u64) -> u64 {
        assert!(count > 0, "0 個からは選べない");
        // 2^64 を `count` で割った余りの分だけ引き直して、偏りを無くす。
        let uneven = count.wrapping_neg() % count;
        loop {
            let x = self.next_u64();
            if x >= uneven {
                return x % count;
            }
        }
    }
}

fn split_mix(at: &mut u64) -> u64 {
    *at = at.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *at;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 種 88 の最初の 16 個。この実装とは別に、JavaScript の BigInt で書いた物から出した値。
    #[test]
    fn s10_a_seed_always_gives_the_same_sixteen_numbers() {
        let mut rng = Rng::new(88);
        for expected in [
            0x7548_6ED8_FA57_77A1,
            0xBC05_301B_7D18_AD41,
            0xB4A8_E7B1_8801_A69E,
            0x7DF8_215A_983E_A4B9,
            0x70B4_BB44_337B_847F,
            0x0D79_0E32_5677_165E,
            0x6A8A_B113_9312_5C18,
            0x20D6_39B5_E392_8351,
            0x27D8_CFAA_0C58_CC72,
            0x9354_1301_03FC_4BF9,
            0xBE3F_98E7_27E0_1FDC,
            0x47D8_E20A_4E22_A97F,
            0xA9C7_180D_BB36_AB38,
            0x34D3_DF13_564B_F216,
            0xA33B_1791_95DC_7110,
            0x3001_981E_7EB0_B381_u64,
        ] {
            assert_eq!(rng.next_u64(), expected);
        }
    }

    /// 2つの式それぞれの、広く使われている見本の値。
    #[test]
    fn both_halves_match_the_well_known_vectors() {
        let mut at = 1_234_567;
        for expected in [
            6_457_827_717_110_365_317,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
        ] {
            assert_eq!(split_mix(&mut at), expected);
        }
        let mut rng = Rng {
            state: [1, 2, 3, 4],
        };
        for expected in [
            11_520,
            0,
            1_509_978_240,
            1_215_971_899_390_074_240,
            1_216_172_134_540_287_360,
        ] {
            assert_eq!(rng.next_u64(), expected);
        }
    }

    #[test]
    fn streams_do_not_disturb_each_other() {
        let (mut a, mut b) = (Rng::stream(5, "a"), Rng::stream(5, "b"));
        let first: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        assert!((0..8).all(|i| b.next_u64() != first[i]));
        let mut again = Rng::stream(5, "a");
        assert!(first.iter().all(|x| again.next_u64() == *x));
        assert_ne!(Rng::stream(6, "a"), Rng::stream(5, "a"));
    }

    #[test]
    fn choices_cover_every_number_evenly() {
        let mut rng = Rng::new(1);
        assert_eq!(rng.below(1), 0);
        let mut counts = [0; 7];
        for _ in 0..70_000 {
            counts[rng.below(7) as usize] += 1;
        }
        assert!(
            counts.iter().all(|c| (9_500..10_500).contains(c)),
            "{counts:?}"
        );
    }
}
