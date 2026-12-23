//! A hash table from pairs of nodes to numbers. The library's own scrambles more than we need. Its order is never used.

pub(crate) struct Table {
    /// The lower node above, or `EMPTY`
    keys: Vec<u64>,
    values: Vec<u32>,
    count: usize,
}

const EMPTY: u64 = u64::MAX;

fn key(a: u32, b: u32) -> u64 {
    (a.min(b) as u64) << 32 | a.max(b) as u64
}

impl Table {
    pub fn for_about(count: usize) -> Table {
        let size = (2 * count + 16).next_power_of_two();
        Table { keys: vec![EMPTY; size], values: vec![0; size], count: 0 }
    }

    /// The place where the key is or could go
    fn place(&self, key: u64) -> usize {
        let mask = self.keys.len() - 1;
        let mut place = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & mask;
        while self.keys[place] != key && self.keys[place] != EMPTY {
            place = (place + 1) & mask;
        }
        place
    }

    pub fn get(&self, a: u32, b: u32) -> Option<u32> {
        let place = self.place(key(a, b));
        if self.keys[place] == EMPTY { None } else { Some(self.values[place]) }
    }

    /// The pair must not be there yet.
    pub fn add(&mut self, a: u32, b: u32, value: u32) {
        if 2 * self.count >= self.keys.len() {
            let mut larger = Table::for_about(2 * self.count);
            for (&key, &value) in self.keys.iter().zip(&self.values) {
                if key != EMPTY {
                    let place = larger.place(key);
                    larger.keys[place] = key;
                    larger.values[place] = value;
                }
            }
            larger.count = self.count;
            *self = larger;
        }
        let place = self.place(key(a, b));
        self.keys[place] = key(a, b);
        self.values[place] = value;
        self.count += 1;
    }
}
