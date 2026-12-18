//! Kunci salinan identik: host yang sama dari vault pribadi dan beberapa team (salinan terpisah, satu per team)
//! dikenali sebagai satu. Penyimpanan & enkripsi tetap per salinan; yang digabung hanya tampilannya.
//! Setara `AppModel.Copies.cs`/`CopyGroups.cs` di Windows. Dipakai agen AI sekarang, halaman Host nanti.

use std::collections::HashMap;

use goshell_core::{Host, SshKey};
use sha2::{Digest, Sha256};

/// Kunci isi dari daftar bagian (di-hash; tidak pernah ditampilkan).
pub fn key(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0x1f]);
    }
    hex(&h.finalize())
}

/// Sidik rahasia untuk pembanding (bukan untuk disimpan): kosong = tidak ada.
pub fn secret(value: Option<&str>) -> String {
    match value {
        None | Some("") => String::new(),
        Some(v) => {
            let d = Sha256::digest(format!("goshell-copy-cmp:{v}").as_bytes());
            hex(&d)[..16].to_string()
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Prioritas sumber: 0 = pribadi, 1 = usulan pribadi ke team, 2 = team yang dikelola (Ketua/Admin), 3 = anggota.
pub fn rank(
    team_id: Option<&str>,
    proposed_team_id: Option<&str>,
    can_manage: impl Fn(&str) -> bool,
) -> i32 {
    match team_id.filter(|t| !t.is_empty()) {
        None => {
            if proposed_team_id.is_some_and(|p| !p.is_empty()) {
                1
            } else {
                0
            }
        }
        Some(t) => {
            if can_manage(t) {
                2
            } else {
                3
            }
        }
    }
}

/// Konteks pembanding host: sidik key & alamat jump host (id salinan berbeda per team).
pub struct HostKeyCtx<'a> {
    key_fp: HashMap<&'a str, &'a str>,
    hosts: HashMap<&'a str, &'a Host>,
}

impl<'a> HostKeyCtx<'a> {
    pub fn new(hosts: &'a [Host], keys: &'a [SshKey]) -> Self {
        let mut key_fp = HashMap::new();
        for k in keys {
            key_fp
                .entry(k.id.as_str())
                .or_insert(k.fingerprint.as_str());
        }
        let mut by_id = HashMap::new();
        for h in hosts {
            by_id.entry(h.id.as_str()).or_insert(h);
        }
        Self {
            key_fp,
            hosts: by_id,
        }
    }

    fn key_ref(&self, id: Option<&str>) -> String {
        match id {
            None => String::new(),
            Some(id) => match self.key_fp.get(id) {
                Some(fp) => format!("fp:{fp}"),
                None => format!("id:{id}"),
            },
        }
    }

    fn host_ref(&self, id: Option<&str>) -> String {
        match id {
            None => String::new(),
            Some(id) => match self.hosts.get(id) {
                Some(h) => format!(
                    "{}:{}:{}",
                    h.hostname.trim().to_lowercase(),
                    h.port,
                    h.username
                ),
                None => format!("id:{id}"),
            },
        }
    }

    /// Kunci isi host (sama dengan HostKey di Windows): label, alamat, akun, auth, rahasia (hash), key, forwarding,
    /// startup snippet, jump host, proxy, env, charset. Grup/tag/warna/ikon tidak ikut (tampilan saja).
    pub fn host_key(&self, h: &Host) -> String {
        let auth = format!("{:?}", h.auth);
        let proxy = h
            .proxy
            .as_ref()
            .map(|p| {
                format!(
                    "{:?}|{}|{}|{}|{}",
                    p.kind,
                    p.host,
                    p.port,
                    p.username.as_deref().unwrap_or(""),
                    secret(p.password.as_deref())
                )
            })
            .unwrap_or_default();
        let env = h
            .env
            .iter()
            .map(|e| format!("{}={}", e.name, e.value))
            .collect::<Vec<_>>()
            .join("\u{1e}");
        key(&[
            "host",
            h.label.trim(),
            &h.hostname.trim().to_lowercase(),
            &h.port.to_string(),
            &h.username,
            &auth,
            &secret(h.password.as_deref()),
            &self.key_ref(h.key_id.as_deref()),
            &h.agent_forwarding.to_string(),
            &h.x11_forwarding.to_string(),
            h.startup_snippet.as_deref().unwrap_or(""),
            &self.host_ref(h.jump_host_id.as_deref()),
            &proxy,
            &env,
            &h.charset,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use goshell_core::AuthMethod;

    fn host(id: &str, team: Option<&str>) -> Host {
        Host {
            id: id.into(),
            hostname: "Web.Example.org".into(),
            label: "web-01".into(),
            group: None,
            tags: vec![],
            color: String::new(),
            port: 22,
            username: "root".into(),
            auth: AuthMethod::Password,
            password: Some("rahasia".into()),
            key_id: None,
            agent_forwarding: false,
            x11_forwarding: false,
            startup_snippet: None,
            jump_host_id: None,
            proxy: None,
            env: vec![],
            charset: "UTF-8".into(),
            terminal_theme: None,
            icon: None,
            os: None,
            team_id: team.map(Into::into),
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 1,
            deleted: false,
        }
    }

    #[test]
    fn salinan_identik_beda_team_kuncinya_sama() {
        let mut a = host("a", Some("t1"));
        let mut b = host("b", Some("t2"));
        a.group = Some("produksi".into());
        b.hostname = "web.example.org ".into();
        let hs = vec![a.clone(), b.clone()];
        let cx = HostKeyCtx::new(&hs, &[]);
        assert_eq!(cx.host_key(&a), cx.host_key(&b));

        let mut c = host("c", None);
        c.password = Some("lain".into());
        assert_ne!(cx.host_key(&a), cx.host_key(&c));
        assert!(!cx.host_key(&a).contains("rahasia"));
    }

    #[test]
    fn peringkat_sumber() {
        assert_eq!(rank(None, None, |_| false), 0);
        assert_eq!(rank(Some(""), Some("t"), |_| false), 1);
        assert_eq!(rank(Some("t"), None, |_| true), 2);
        assert_eq!(rank(Some("t"), None, |_| false), 3);
    }
}
