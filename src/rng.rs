pub trait Rng {
    fn next_u64(&mut self) -> u64;                  // the only method each generator must write

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = (hi - lo + 1) as u64;
        lo + (self.next_u64() % span) as i32
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < p
    }
}

pub struct SplitMix64 { state: u64 }

impl SplitMix64 {
    pub fn new(seed: String) -> SplitMix64 {
        let seedu64: u64 = match seed.parse() {
            Ok(n) => n,
            Err(_) => {
                panic!("bad seed: {}", seed);
            }
        };
        SplitMix64 { state: seedu64 }
    }
}

impl Rng for SplitMix64 {

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
}