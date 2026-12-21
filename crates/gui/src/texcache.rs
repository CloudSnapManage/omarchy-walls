//! Texture LRU — caps GPU/RAM usage for decoded images (default 256 MB).

use egui::{TextureHandle, TextureId};
use std::collections::HashMap;

use crate::decode_pool::{DecodeKey, Tier};

pub struct TexEntry {
    pub handle: TextureHandle,
    pub bytes: usize,
    pub w: u32,
    pub h: u32,
    last_used: u64,
}

pub struct TexCache {
    map: HashMap<DecodeKey, TexEntry>,
    bytes: usize,
    cap_bytes: usize,
    tick: u64,
}

impl TexCache {
    pub fn new(cap_mb: u32) -> Self {
        Self {
            map: HashMap::new(),
            bytes: 0,
            cap_bytes: mb_to_bytes(cap_mb),
            tick: 0,
        }
    }

    pub fn set_cap_mb(&mut self, mb: u32) {
        self.cap_bytes = mb_to_bytes(mb);
        self.evict_to_fit();
    }

    pub fn cap_bytes(&self) -> usize {
        self.cap_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn contains(&self, key: &DecodeKey) -> bool {
        self.map.contains_key(key)
    }

    pub fn insert(&mut self, key: DecodeKey, handle: TextureHandle, w: u32, h: u32) {
        self.tick += 1;
        let bytes = (w as usize) * (h as usize) * 4;
        if let Some(old) = self.map.remove(&key) {
            self.bytes -= old.bytes;
        }
        self.map.insert(
            key,
            TexEntry {
                handle,
                bytes,
                w,
                h,
                last_used: self.tick,
            },
        );
        self.bytes += bytes;
        self.evict_to_fit();
    }

    /// Touch and return the entry (updates LRU order).
    pub fn get(&mut self, key: &DecodeKey) -> Option<&TexEntry> {
        self.tick += 1;
        let tick = self.tick;
        if let Some(e) = self.map.get_mut(key) {
            e.last_used = tick;
            Some(e)
        } else {
            None
        }
    }

    pub fn get_id(&mut self, key: &DecodeKey) -> Option<TextureId> {
        self.get(key).map(|e| e.handle.id())
    }

    /// Look up dimensions without touching LRU order.
    pub fn dims(&self, key: &DecodeKey) -> Option<(u32, u32)> {
        self.map.get(key).map(|e| (e.w, e.h))
    }

    pub fn remove_tier(&mut self, tier: Tier) {
        let keys: Vec<DecodeKey> = self
            .map
            .keys()
            .filter(|k| k.tier == tier)
            .cloned()
            .collect();
        for k in keys {
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.bytes;
            }
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }

    fn evict_to_fit(&mut self) {
        while self.bytes > self.cap_bytes && !self.map.is_empty() {
            let victim = self
                .map
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim) = victim else { break };
            if let Some(e) = self.map.remove(&victim) {
                self.bytes -= e.bytes;
            }
        }
    }
}

fn mb_to_bytes(mb: u32) -> usize {
    (mb.max(16) as usize) * 1024 * 1024
}
