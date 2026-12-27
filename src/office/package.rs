//! Parties d'un document Office moderne (OPC) : un ZIP et ses relations.
use super::bytes::{u16_at, u32_at};
use super::inflate::inflate;
use super::xml::{self, Node};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

/// Plafond d'une partie, puis de toutes les parties lues pour un aperçu.
const PART: usize = 96 * 1024 * 1024;
const TOTAL: usize = 256 * 1024 * 1024;

struct Entry {
    method: u16,
    packed: usize,
    offset: usize,
}

pub struct Package<'a> {
    bytes: &'a [u8],
    entries: HashMap<String, Entry>,
    left: Cell<usize>,
}

#[derive(Clone, Debug)]
pub struct Relation {
    /// Dernier segment du type : « image », « slideLayout »…
    pub kind: String,
    pub target: String,
}

pub type Relations = HashMap<String, Relation>;

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        let tail = bytes.len().saturating_sub(65_557);
        let end = tail + bytes[tail..].windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let mut at = u32_at(bytes, end + 16)? as usize;
        let mut entries = HashMap::new();
        while bytes.get(at..at + 4) == Some(b"PK\x01\x02") && entries.len() < 50_000 {
            let word = |o| u16_at(bytes, at + o).map(usize::from);
            let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + word(28)?)?);
            entries.insert(
                name.replace('\\', "/").to_lowercase(),
                Entry {
                    method: u16_at(bytes, at + 10)?,
                    packed: u32_at(bytes, at + 20)? as usize,
                    offset: u32_at(bytes, at + 42)? as usize,
                },
            );
            at += 46 + word(28)? + word(30)? + word(32)?;
        }
        Some(Self {
            bytes,
            entries,
            left: Cell::new(TOTAL),
        })
    }

    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self
            .entries
            .get(&name.trim_start_matches('/').to_lowercase())?;
        let names = usize::from(u16_at(self.bytes, entry.offset + 26)?);
        let extra = usize::from(u16_at(self.bytes, entry.offset + 28)?);
        let start = entry.offset + 30 + names + extra;
        let packed = self.bytes.get(start..start.checked_add(entry.packed)?)?;
        let limit = PART.min(self.left.get());
        let bytes = match entry.method {
            0 if packed.len() <= limit => packed.to_vec(),
            8 => inflate(packed, limit)?,
            _ => return None,
        };
        self.left.set(self.left.get() - bytes.len());
        Some(bytes)
    }

    pub fn shared(&self, name: &str) -> Option<Arc<[u8]>> {
        self.read(name).map(Arc::from)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.read(name).map(xml::decode)
    }

    pub fn xml(&self, name: &str) -> Option<Node> {
        xml::parse(&self.text(name)?)
    }

    /// Relations d'une partie. Les cibles externes sont ignorées : rien n'est téléchargé.
    pub fn relations(&self, part: &str) -> Relations {
        let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
        let rels = self.xml(&format!("{folder}/_rels/{file}.rels"));
        let mut out = HashMap::new();
        for r in rels.iter().flat_map(|n| n.all("Relationship")) {
            if r.attr("TargetMode") == Some("External") {
                continue;
            }
            if let (Some(id), Some(kind), Some(target)) =
                (r.attr("Id"), r.attr("Type"), r.attr("Target"))
            {
                let kind = kind.rsplit('/').next().unwrap_or(kind).to_string();
                let target = resolve(folder, target);
                out.insert(id.to_string(), Relation { kind, target });
            }
        }
        out
    }

    /// Partie principale, annoncée par la relation racine.
    pub fn main(&self) -> Option<String> {
        let relations = self.relations("");
        let main = relations.into_values().find(|r| r.kind == "officeDocument");
        main.map(|r| r.target)
    }
}

pub fn of_kind<'r>(relations: &'r Relations, kind: &str) -> Option<&'r str> {
    let found = relations.values().find(|r| r.kind == kind);
    found.map(|r| r.target.as_str())
}

fn resolve(folder: &str, target: &str) -> String {
    let mut parts: Vec<&str> = match target.starts_with('/') {
        true => Vec::new(),
        false => folder.split('/').filter(|p| !p.is_empty()).collect(),
    };
    for piece in target.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}
