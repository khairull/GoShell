//! Daftar server untuk alat agen (daftar_server / jalankan). Logika murni, diuji unit.
//! Satu entri per kelompok salinan identik (`copies.rs`): host yang sama yang dibagikan ke beberapa team adalah
//! SATU server bagi agen. Salinan yang isinya berbeda tetap entri terpisah; bila labelnya kembar, nama diberi
//! akhiran sumber "(Team A)" / "(Pribadi)", lalu "#<id6>" bila masih kembar. Setara AgentServers.cs di Windows.

use std::collections::{HashMap, HashSet};

use goshell_core::ai::text as at;

use super::hub::HostInfo;

pub const PERSONAL: &str = "Pribadi";

#[derive(Debug, Clone)]
pub struct ServerEntry {
    /// Nama untuk parameter `server`, audit, dan persetujuan.
    pub name: String,
    /// Salinan utama: dipakai untuk menyambung.
    pub primary: HostInfo,
    /// Id semua salinan (utama paling depan).
    pub copy_ids: Vec<String>,
    /// Sumber salinan ("Pribadi" / nama team), unik, urut salinan.
    pub sources: Vec<String>,
}

impl ServerEntry {
    pub fn has(&self, host_id: &str) -> bool {
        self.copy_ids.iter().any(|i| i == host_id)
    }

    /// Nama team pemilik salinan (tanpa "Pribadi").
    pub fn teams(&self) -> Vec<&str> {
        self.sources
            .iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty() && *s != PERSONAL)
            .collect()
    }
}

pub fn build(hosts: Vec<HostInfo>) -> Vec<ServerEntry> {
    // Kelompokkan menurut kunci isi; urutan kemunculan pertama dipertahankan; kunci kosong tidak pernah digabung
    let mut order: Vec<String> = vec![];
    let mut buckets: HashMap<String, Vec<HostInfo>> = HashMap::new();
    for (i, h) in hosts.into_iter().enumerate() {
        let k = if h.copy_key.is_empty() {
            format!("\0solo{i}")
        } else {
            h.copy_key.clone()
        };
        if !buckets.contains_key(&k) {
            order.push(k.clone());
        }
        buckets.entry(k).or_default().push(h);
    }
    let mut list: Vec<ServerEntry> = order
        .into_iter()
        .map(|k| {
            let mut copies = buckets.remove(&k).unwrap_or_default();
            copies.sort_by(|a, b| a.rank.cmp(&b.rank).then(b.updated_at.cmp(&a.updated_at)));
            let mut seen = HashSet::new();
            let sources = copies
                .iter()
                .map(|c| c.source.clone())
                .filter(|s| seen.insert(s.clone()))
                .collect();
            let primary = copies[0].clone();
            ServerEntry {
                name: at::server_name(&primary.label, &primary.id),
                copy_ids: copies.iter().map(|c| c.id.clone()).collect(),
                sources,
                primary,
            }
        })
        .collect();
    disambiguate(&mut list, |e| {
        format!("{} ({})", e.name, e.sources.join(", "))
    });
    disambiguate(&mut list, |e| {
        let short: String = e
            .primary
            .id
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(6)
            .collect();
        format!("{} #{short}", e.name)
    });
    list.sort_by_key(|e| e.name.to_lowercase());
    list
}

fn disambiguate(list: &mut [ServerEntry], rename: impl Fn(&ServerEntry) -> String) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for e in list.iter() {
        *count.entry(e.name.to_lowercase()).or_default() += 1;
    }
    for e in list.iter_mut() {
        if count[&e.name.to_lowercase()] > 1 {
            e.name = rename(e);
        }
    }
}

/// Entri yang namanya cocok (tanpa membedakan huruf besar/kecil).
pub fn find<'a>(entries: &'a [ServerEntry], name: &str) -> Option<&'a ServerEntry> {
    let name = name.trim();
    let name = name.to_lowercase();
    entries.iter().find(|e| e.name.to_lowercase() == name)
}

/// Entri yang memuat salinan host ini (mis. tab yang dibuka dari salinan team lain).
pub fn of<'a>(entries: &'a [ServerEntry], host_id: &str) -> Option<&'a ServerEntry> {
    entries.iter().find(|e| e.has(host_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(id: &str, label: &str, key: &str, source: &str, rank: i32, updated_at: i64) -> HostInfo {
        HostInfo {
            id: id.into(),
            label: label.into(),
            copy_key: key.into(),
            source: source.into(),
            rank,
            updated_at,
            team: source != PERSONAL,
            ..Default::default()
        }
    }

    #[test]
    fn identik_dua_team_jadi_satu_entri() {
        let list = build(vec![
            h("a1", "web-01", "K", "Team A", 3, 5),
            h("b1", "web-01", "K", "Team B", 2, 1),
        ]);
        assert_eq!(list.len(), 1);
        let e = &list[0];
        assert_eq!(e.name, "web-01");
        assert_eq!(e.primary.id, "b1", "team yang dikelola diutamakan");
        assert_eq!(e.copy_ids, vec!["b1", "a1"]);
        assert_eq!(e.teams(), vec!["Team B", "Team A"]);
        assert!(find(&list, " WEB-01 ").is_some());
        assert_eq!(of(&list, "a1").map(|e| e.name.as_str()), Some("web-01"));
    }

    #[test]
    fn kembar_beda_isi_diberi_akhiran_sumber() {
        let list = build(vec![
            h("a1", "web-01", "K1", "Team A", 3, 1),
            h("p1", "web-01", "K2", PERSONAL, 0, 1),
            h("x1", "db", "K3", PERSONAL, 0, 1),
        ]);
        let names: Vec<_> = list.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["db", "web-01 (Pribadi)", "web-01 (Team A)"]);
    }

    #[test]
    fn kembar_sumber_sama_diberi_akhiran_id() {
        let list = build(vec![
            h("abc-123-xyz", "web-01", "K1", PERSONAL, 0, 1),
            h("def-456-uvw", "web-01", "K2", PERSONAL, 0, 1),
        ]);
        let names: Vec<_> = list.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["web-01 (Pribadi) #abc123", "web-01 (Pribadi) #def456"]
        );
    }

    #[test]
    fn label_kosong_dan_tanpa_kunci() {
        let list = build(vec![
            h("a1b2c3d4", "", "", PERSONAL, 0, 1),
            h("s2", "x", "", PERSONAL, 0, 1),
            h("s3", "y", "", PERSONAL, 0, 1),
        ]);
        assert_eq!(list.len(), 3, "kunci kosong tidak digabung");
        assert_eq!(list[0].name, "server-a1b2c3");
    }
}
