pub struct Random {
    state: u64,
}

impl Random {
    pub fn new(seed: u64) -> Random {
        Random { state: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1 }
    }

    pub fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// True once in so many times.
    pub fn chance(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    pub fn key(&mut self, keys: usize, long: bool) -> Vec<u8> {
        let number = self.below(keys);
        // Its size depends on the number, so that it is the same key each time. One key is empty.
        let size = if number == 0 {
            0
        } else if long {
            2 + number * 37 % 511
        } else {
            2 + number % 9
        };
        let mut key = vec![(number % 251) as u8; size];
        if size > 0 {
            key[0] = (number / 256) as u8;
            key[1] = (number % 256) as u8;
        }
        key
    }

    pub fn value(&mut self, long: bool) -> Vec<u8> {
        let size = if self.chance(20) { 1024 } else { self.below(if long { 600 } else { 40 }) };
        let byte = self.next() as u8;
        vec![byte; size]
    }
}
