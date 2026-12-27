//! Conteneur OLE (CFB) des anciens formats Office : un petit système de fichiers.
use super::bytes::{u16_at, u32_at, utf16};

const NONE: u32 = 0xFFFF_FFFF;
const MAX_ENTRIES: usize = 100_000;

pub struct Entry {
    pub name: String,
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: usize,
}

pub struct Compound<'a> {
    bytes: &'a [u8],
    sector: usize,
    mini_sector: usize,
    cutoff: usize,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini: Vec<u8>,
    pub entries: Vec<Entry>,
}

impl<'a> Compound<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
            return None;
        }
        let shift = |at| u16_at(bytes, at).filter(|s| (6..=16).contains(s));
        let mut file = Self {
            bytes,
            sector: 1 << shift(30)?,
            mini_sector: 1 << shift(32)?,
            cutoff: u32_at(bytes, 56)? as usize,
            fat: Vec::new(),
            mini_fat: Vec::new(),
            mini: Vec::new(),
            entries: Vec::new(),
        };
        let mut tables: Vec<u32> = (0..109).filter_map(|i| u32_at(bytes, 76 + i * 4)).collect();
        let most = bytes.len() / file.sector + 1;
        let mut next = u32_at(bytes, 68)?;
        let per = file.sector / 4 - 1;
        for _ in 0..most {
            let Some(block) = file.block(next) else { break };
            tables.extend((0..per).filter_map(|i| u32_at(block, i * 4)));
            next = u32_at(block, per * 4)?;
        }
        for table in tables.into_iter().filter(|t| *t < NONE - 4).take(most) {
            let block = file.block(table)?;
            let words = block.chunks_exact(4);
            file.fat
                .extend(words.map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])));
        }
        let directory = file.chain(u32_at(bytes, 48)?, usize::MAX);
        for raw in directory.chunks_exact(128).take(MAX_ENTRIES) {
            let length = usize::from(u16_at(raw, 64)?).clamp(2, 64) - 2;
            file.entries.push(Entry {
                name: utf16(&raw[..length]),
                kind: raw[66],
                left: u32_at(raw, 68)?,
                right: u32_at(raw, 72)?,
                child: u32_at(raw, 76)?,
                start: u32_at(raw, 116)?,
                size: u32_at(raw, 120)? as usize,
            });
        }
        let table = file.chain(u32_at(bytes, 60)?, usize::MAX);
        file.mini_fat = table
            .chunks_exact(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let root = file.entries.first()?;
        file.mini = file.chain(root.start, root.size);
        Some(file)
    }

    fn block(&self, index: u32) -> Option<&'a [u8]> {
        let start = (index as usize).checked_add(1)?.checked_mul(self.sector)?;
        // Le dernier secteur d'un fichier peut être incomplet.
        self.bytes
            .get(start..self.bytes.len().min(start + self.sector))
    }

    /// Suite de secteurs, limitée à la taille du fichier : une boucle ne peut pas durer.
    fn chain(&self, start: u32, size: usize) -> Vec<u8> {
        let size = size.min(self.bytes.len());
        let mut out = Vec::new();
        let mut at = start;
        while out.len() < size {
            let Some(block) = self.block(at).filter(|b| !b.is_empty()) else {
                break;
            };
            out.extend(block);
            at = self.fat.get(at as usize).copied().unwrap_or(NONE);
        }
        out.truncate(size);
        out
    }

    /// Enfants directs d'un dossier ; la racine est l'entrée 0.
    pub fn children(&self, folder: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut stack = vec![self.entries.get(folder).map_or(NONE, |e| e.child)];
        let mut seen = vec![false; self.entries.len()];
        while let Some(at) = stack.pop() {
            let at = at as usize;
            let Some(entry) = self.entries.get(at) else {
                continue;
            };
            if std::mem::replace(&mut seen[at], true) {
                continue;
            }
            found.push(at);
            stack.extend([entry.left, entry.right]);
        }
        found.sort_unstable();
        found
    }

    pub fn is_folder(&self, entry: usize) -> bool {
        self.entries.get(entry).is_some_and(|e| e.kind == 1)
    }

    pub fn lookup(&self, folder: usize, name: &str) -> Option<usize> {
        let mut children = self.children(folder).into_iter();
        children.find(|i| self.entries[*i].name.eq_ignore_ascii_case(name))
    }

    pub fn read(&self, entry: usize) -> Vec<u8> {
        let Some(e) = self.entries.get(entry).filter(|e| e.kind == 2) else {
            return Vec::new();
        };
        if e.size >= self.cutoff {
            return self.chain(e.start, e.size);
        }
        let mut out = Vec::new();
        let mut at = e.start as usize;
        while out.len() < e.size {
            let start = at.saturating_mul(self.mini_sector);
            let end = self.mini.len().min(start.saturating_add(self.mini_sector));
            let Some(block) = self.mini.get(start..end).filter(|b| !b.is_empty()) else {
                break;
            };
            out.extend(block);
            at = self.mini_fat.get(at).copied().unwrap_or(NONE) as usize;
        }
        out.truncate(e.size);
        out
    }

    /// Flux placé à la racine.
    pub fn stream(&self, name: &str) -> Option<Vec<u8>> {
        self.lookup(0, name).map(|i| self.read(i))
    }
}
