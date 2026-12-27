//! Décompression DEFLATE (RFC 1951), bornée par la taille attendue.

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u64,
    count: u32,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            // Au-delà de la fin, des zéros : `overrun` le détecte ensuite.
            let byte = self.data.get(self.at).copied().unwrap_or(0);
            self.hold |= u64::from(byte) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }
    fn take(&mut self, n: u32) -> usize {
        if self.count < n {
            self.fill();
        }
        let value = self.hold & ((1 << n) - 1);
        self.hold >>= n;
        self.count -= n;
        value as usize
    }
    fn overrun(&self) -> bool {
        self.at.saturating_sub(self.count as usize / 8) > self.data.len()
    }
}

/// Bits lus d'un coup ; les codes plus longs suivent le décodage canonique.
const FAST: u32 = 10;

struct Codes {
    /// Longueur sur 4 bits, puis symbole ; zéro si le code est plus long que `FAST`.
    fast: Vec<u16>,
    count: [u16; 16],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Self {
        let mut count = [0u16; 16];
        for l in lengths {
            count[usize::from(*l)] += 1;
        }
        count[0] = 0;
        let mut start = [0u16; 16];
        let mut code = [0u32; 16];
        for i in 1..16 {
            start[i] = start[i - 1] + count[i - 1];
            code[i] = (code[i - 1] + u32::from(count[i - 1])) << 1;
        }
        let mut symbols = vec![0; lengths.len()];
        let mut fast = vec![0u16; 1 << FAST];
        for (symbol, length) in lengths.iter().enumerate().filter(|(_, l)| **l > 0) {
            let l = usize::from(*length);
            symbols[usize::from(start[l])] = symbol as u16;
            start[l] += 1;
            let bits = u32::from(*length);
            if bits <= FAST && code[l] < 1 << bits {
                let mut at = (code[l].reverse_bits() >> (32 - bits)) as usize;
                while at < fast.len() {
                    fast[at] = u16::from(*length) << 12 | symbol as u16;
                    at += 1 << bits;
                }
            }
            code[l] += 1;
        }
        Self {
            fast,
            count,
            symbols,
        }
    }

    fn read(&self, bits: &mut Bits) -> Option<usize> {
        if bits.count < 15 {
            bits.fill();
        }
        let hit = self.fast[(bits.hold & ((1 << FAST) - 1)) as usize];
        if hit != 0 {
            let length = u32::from(hit >> 12);
            bits.hold >>= length;
            bits.count -= length;
            return Some(usize::from(hit & 0xFFF));
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..16 {
            code |= bits.take(1) as i32;
            let count = i32::from(self.count[length]);
            if code - count < first {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .map(|s| usize::from(*s));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// `None` si les données sont abîmées ou dépassent `limit` octets.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    const LENGTH: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const DISTANCE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut bits = Bits {
        data,
        at: 0,
        hold: 0,
        count: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1) == 1;
        let (literals, distances) = match bits.take(2) {
            0 => {
                let skip = bits.count % 8;
                bits.take(skip);
                let length = bits.take(16);
                if bits.take(16) != length ^ 0xFFFF {
                    return None;
                }
                let from = bits.at - bits.count as usize / 8;
                let block = data.get(from..from + length)?;
                if out.len() + length > limit {
                    return None;
                }
                out.extend(block);
                (bits.at, bits.hold, bits.count) = (from + length, 0, 0);
                if last {
                    return Some(out);
                }
                continue;
            }
            1 => {
                let mut lengths = [8u8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                (Codes::new(&lengths), Codes::new(&[5; 30]))
            }
            2 => {
                let (l, d, c) = (bits.take(5) + 257, bits.take(5) + 1, bits.take(4) + 4);
                let mut lengths = [0u8; 19];
                for place in &ORDER[..c] {
                    lengths[*place] = bits.take(3) as u8;
                }
                let codes = Codes::new(&lengths);
                let mut lengths: Vec<u8> = Vec::with_capacity(l + d);
                while lengths.len() < l + d {
                    let (value, times) = match codes.read(&mut bits)? {
                        s @ 0..=15 => (s as u8, 1),
                        16 => (*lengths.last()?, 3 + bits.take(2)),
                        17 => (0, 3 + bits.take(3)),
                        _ => (0, 11 + bits.take(7)),
                    };
                    lengths.resize(lengths.len() + times, value);
                }
                if lengths.len() != l + d {
                    return None;
                }
                (Codes::new(&lengths[..l]), Codes::new(&lengths[l..]))
            }
            _ => return None,
        };
        loop {
            match literals.read(&mut bits)? {
                s @ 0..=255 => out.push(s as u8),
                256 => break,
                s => {
                    let i = s - 257;
                    let extra = match i {
                        8..=27 => (i as u32 - 4) / 4,
                        _ => 0,
                    };
                    let length = usize::from(*LENGTH.get(i)?) + bits.take(extra);
                    let i = distances.read(&mut bits)?;
                    let extra = (i as u32 / 2).saturating_sub(1);
                    let distance = usize::from(*DISTANCE.get(i)?) + bits.take(extra);
                    let from = out.len().checked_sub(distance)?;
                    for k in from..from + length {
                        out.push(out[k]);
                    }
                }
            }
            if out.len() > limit || bits.overrun() {
                return None;
            }
        }
        if last {
            return Some(out);
        }
    }
}
