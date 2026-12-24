//! Tes alur hub dengan terminal tiruan yang meniru shell POSIX (gema, penanda OSC 133, prompt) dan shell non-POSIX.

use super::*;
use serde_json::json;
use std::collections::VecDeque;

const PROMPT: &str = "budi@web-01:~$ ";

#[derive(Clone)]
enum Script {
    Out(&'static str, i32),
    /// Tidak pernah selesai (tanpa penanda D).
    Hang,
    /// Mencetak prompt input lalu menunggu.
    Ask(&'static str),
}

#[derive(Default)]
struct Fake {
    hub: OnceLock<Weak<Hub>>,
    hosts: Vec<HostInfo>,
    non_posix: HashSet<String>,
    open: Mutex<HashMap<String, String>>,
    script: Mutex<HashMap<String, Script>>,
    writes: Mutex<Vec<(String, String)>>,
    screen: Mutex<HashMap<String, Vec<u8>>>,
    opened: Mutex<Vec<(String, String, Option<String>)>>,
    flashes: Mutex<Vec<String>>,
    audits: Mutex<Vec<(String, String, String, bool)>>,
    shots: Mutex<Vec<super::super::hub_shots::ShotRow>>,
    shot_dir: OnceLock<std::path::PathBuf>,
}

impl Fake {
    fn hub(&self) -> Arc<Hub> {
        self.hub.get().unwrap().upgrade().unwrap()
    }
    /// Output server: lewat hub (seperti loop sesi), hasilnya dicatat sebagai layar.
    fn out(&self, sid: &str, data: &str) {
        let fwd = self.hub().output(sid, data.as_bytes());
        self.screen
            .lock()
            .unwrap()
            .entry(sid.into())
            .or_default()
            .extend(fwd);
    }
    fn screen_of(&self, sid: &str) -> String {
        String::from_utf8_lossy(self.screen.lock().unwrap().get(sid).map_or(&[][..], |v| v))
            .into_owned()
    }
    fn audit_kinds(&self) -> Vec<String> {
        self.audits
            .lock()
            .unwrap()
            .iter()
            .map(|a| a.0.clone())
            .collect()
    }
    fn agent_writes(&self) -> Vec<String> {
        self.writes
            .lock()
            .unwrap()
            .iter()
            .map(|w| w.1.clone())
            .collect()
    }
}

impl Terminals for Arc<Fake> {
    fn hosts(&self) -> Vec<HostInfo> {
        self.hosts.clone()
    }
    fn open_sessions(&self, host_id: &str) -> Vec<String> {
        self.open
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, h)| *h == host_id)
            .map(|(s, _)| s.clone())
            .collect()
    }
    fn is_open(&self, sid: &str) -> bool {
        self.open.lock().unwrap().contains_key(sid)
    }
    fn open_tab(&self, host_id: &str, sid: &str, beside: Option<&str>) {
        self.opened
            .lock()
            .unwrap()
            .push((host_id.into(), sid.into(), beside.map(str::to_string)));
        let me = self.clone();
        let (h, s) = (host_id.to_string(), sid.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            me.open.lock().unwrap().insert(s.clone(), h.clone());
            let banner = if me.non_posix.contains(&h) {
                "Windows PowerShell\r\nPS C:\\> "
            } else {
                "Welcome to Ubuntu\r\nLast login: kemarin\r\n"
            };
            me.out(&s, banner);
            if !me.non_posix.contains(&h) {
                tokio::time::sleep(Duration::from_millis(5)).await;
                me.out(&s, PROMPT);
            }
        });
    }
    fn write(&self, sid: &str, data: Vec<u8>) -> BoxFut<Result<(), String>> {
        let me = self.clone();
        let sid = sid.to_string();
        Box::pin(async move {
            let text = String::from_utf8_lossy(&data).into_owned();
            me.writes.lock().unwrap().push((sid.clone(), text.clone()));
            let host = me
                .open
                .lock()
                .unwrap()
                .get(&sid)
                .cloned()
                .ok_or("tab tertutup")?;
            let me2 = me.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(3)).await;
                if text == "\u{3}" {
                    me2.out(&sid, "^C\r\n");
                    me2.out(&sid, PROMPT);
                    return;
                }
                if me2.non_posix.contains(&host) {
                    me2.out(
                        &sid,
                        &format!(
                            "{}\r\nprintf : Istilah tidak dikenali\r\nPS C:\\> ",
                            text.replace('\r', " ")
                        ),
                    );
                    return;
                }
                let nonce = text
                    .split("133;C;")
                    .nth(1)
                    .map(|r| r[..12].to_string())
                    .unwrap();
                // Perintah agen di subshell `( … )`, persiapan tab di grup `{ … }`
                let body = text
                    .split("; ( ")
                    .nth(1)
                    .and_then(|r| r.split("\r) ;").next())
                    .or_else(|| {
                        text.split("; { ")
                            .nth(1)
                            .and_then(|r| r.split("\r} ;").next())
                    })
                    .unwrap()
                    .replace('\r', "\n");
                // Gema baris yang diketik (tty), lalu penanda C, output, penanda D, prompt
                me2.out(
                    &sid,
                    &format!(
                        "{}\r\n",
                        text.trim_end_matches('\r').replace('\r', "\r\n> ")
                    ),
                );
                me2.out(&sid, &format!("\x1b]133;C;{nonce}\x07"));
                let script = me2.script.lock().unwrap().get(&body).cloned();
                match script {
                    Some(Script::Hang) => {}
                    Some(Script::Ask(p)) => me2.out(&sid, p),
                    Some(Script::Out(o, code)) => {
                        me2.out(&sid, o);
                        me2.out(&sid, &format!("\x1b]133;D;{code};{nonce}\x07{PROMPT}"));
                    }
                    None => {
                        let o = if body == at::ENV_COMMAND {
                            String::new()
                        } else {
                            "ok\r\n".into()
                        };
                        me2.out(&sid, &format!("{o}\x1b]133;D;0;{nonce}\x07{PROMPT}"));
                    }
                }
            });
            Ok(())
        })
    }
    fn emit(&self, sid: &str, data: Vec<u8>) {
        self.screen
            .lock()
            .unwrap()
            .entry(sid.into())
            .or_default()
            .extend(data);
    }
    fn flash(&self, message: &str) {
        self.flashes.lock().unwrap().push(message.into());
    }
    fn changed(&self) {}
    fn audit(&self, kind: &str, target: &str, detail: &str, ok: bool) {
        self.audits
            .lock()
            .unwrap()
            .push((kind.into(), target.into(), detail.into(), ok));
    }
    fn shots(&self) -> Result<Vec<super::super::hub_shots::ShotRow>, String> {
        Ok(self.shots.lock().unwrap().clone())
    }
    fn shot_read(&self, id: &str) -> Result<(goshell_core::ShotMeta, Vec<u8>), String> {
        let rows = self.shots.lock().unwrap();
        let r = rows.iter().find(|r| r.id == id).ok_or("tidak ada")?;
        Ok((r.meta.clone(), format!("PNG-{id}").into_bytes()))
    }
    fn shot_take(
        &self,
        sid: &str,
        agent_label: &str,
        note: Option<String>,
    ) -> BoxFut<Result<super::super::hub_shots::AgentShot, String>> {
        let meta = goshell_core::ShotMeta {
            v: 1,
            time: "2026-12-15T10:00:00.000+08:00".into(),
            menu: "Terminal".into(),
            source: "terminal".into(),
            note,
            width: 800,
            height: 600,
            text: Some(format!("layar {sid}\npassword=hunter2")),
            agent: Some(agent_label.into()),
            ..Default::default()
        };
        Box::pin(async move {
            Ok(super::super::hub_shots::AgentShot {
                id: "20261215-100000".into(),
                meta,
                png: b"PNG-AGEN".to_vec(),
            })
        })
    }
    fn agent_shot_dir(&self, agent: &str, token: &str) -> std::path::PathBuf {
        self.shot_dir.get().unwrap().join(agent).join(&token[..8])
    }
}

#[derive(Default)]
struct FakeApprover {
    answers: Mutex<VecDeque<Option<String>>>,
    asked: Mutex<Vec<ApprovalRequest>>,
}

impl Approver for Arc<FakeApprover> {
    fn ask(&self, req: ApprovalRequest) -> BoxFut<Option<String>> {
        let ans = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Some(req.command.clone()));
        self.asked.lock().unwrap().push(req);
        Box::pin(async move { ans })
    }
}

struct Env {
    hub: Arc<Hub>,
    fake: Arc<Fake>,
    appr: Arc<FakeApprover>,
    bridge: Arc<Bridge>,
    ctx: Arc<AgentCtx>,
    _dir: tempfile::TempDir,
}

impl Env {
    async fn new() -> Self {
        Self::with(vec![
            HostInfo {
                id: "h1".into(),
                label: "web-01".into(),
                group: Some("produksi".into()),
                tags: vec!["nginx".into()],
                os: Some("Ubuntu 24.04".into()),
                ..Default::default()
            },
            HostInfo {
                id: "h2".into(),
                label: "router".into(),
                os: Some("MikroTik RouterOS 7".into()),
                ..Default::default()
            },
            HostInfo {
                id: "h3".into(),
                label: "win-ps".into(),
                team: true,
                source: "Ops".into(),
                ..Default::default()
            },
            HostInfo {
                id: "a1b2c3d4".into(),
                label: "".into(),
                ..Default::default()
            },
        ])
        .await
    }

    async fn with(hosts: Vec<HostInfo>) -> Self {
        let fake = Arc::new(Fake {
            hosts,
            non_posix: ["h3".to_string()].into(),
            ..Default::default()
        });
        let appr = Arc::new(FakeApprover::default());
        let hub = Hub::new(
            Arc::new(fake.clone()),
            Arc::new(appr.clone()),
            Timing { scale: 0.02 },
        );
        fake.hub.set(Arc::downgrade(&hub)).ok();
        // /tmp: TMPDIR macOS terlalu panjang untuk batas path socket 104 byte
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        fake.shot_dir.set(dir.path().join("agen")).ok();
        let bridge = Bridge::start(Some(dir.path().join("s")), hub.clone()).unwrap();
        hub.set_bridge(&bridge);
        let ctx = bridge.register("claude", "Claude Code");
        hub.add_agent(ctx.clone(), Some("tab-agen".into()), None);
        Self {
            hub,
            fake,
            appr,
            bridge,
            ctx,
            _dir: dir,
        }
    }
    async fn call(&self, name: &str, args: Value) -> (String, bool) {
        self.hub.call_tool(self.ctx.clone(), name, args).await
    }
    async fn run(&self, cmd: &str) -> (String, bool) {
        self.call(
            "jalankan",
            json!({ "server": "web-01", "perintah": cmd, "alasan": "cek", "tunggu_dtk": 5 }),
        )
        .await
    }
    fn script(&self, cmd: &str, s: Script) {
        self.fake.script.lock().unwrap().insert(cmd.into(), s);
    }
    fn line(text: &str, key: &str) -> String {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}: ")).map(str::to_string))
            .unwrap_or_default()
    }
}

#[tokio::test]
async fn jalankan_selesai_dengan_persiapan_tab_audit_dan_output_tersaring() {
    let e = Env::new().await;
    e.script(
        "cat /var/www/.env",
        Script::Out("DB_PASSWORD=hunter2\r\nPORT=80\r\n", 0),
    );
    let (r, err) = e.run("cat /var/www/.env").await;
    assert!(!err, "{r}");
    assert_eq!(Env::line(&r, "status"), "selesai");
    assert_eq!(Env::line(&r, "exit_code"), "0");
    assert_eq!(Env::line(&r, "kelas"), "sensitif");
    assert!(
        r.contains("PORT=80") && !r.contains("hunter2"),
        "output tersaring: {r}"
    );
    // Tab dibuka di samping tab agen, persiapan tab (uji POSIX) lebih dulu, lalu perintah
    let opened = e.fake.opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0, "h1");
    assert_eq!(opened[0].2.as_deref(), Some("tab-agen"));
    let w = e.fake.agent_writes();
    assert!(
        w[0].contains("HISTCONTROL") && w[1].contains("cat /var/www/.env"),
        "{w:?}"
    );
    assert!(
        w.iter().all(|x| x.starts_with(" printf")),
        "semua diawali spasi (tidak masuk riwayat)"
    );
    // Persetujuan membawa kelas & peringatan
    let asked = e.appr.asked.lock().unwrap().clone();
    assert_eq!(asked[0].class, AgentClass::Sensitive);
    assert!(asked[0].warning.is_some());
    // Audit: tab dibuka + exec (detail tanpa rahasia; output berupa hash)
    let kinds = e.fake.audit_kinds();
    assert!(
        kinds.contains(&"ai.tab.open".into()) && kinds.contains(&"ai.exec".into()),
        "{kinds:?}"
    );
    let exec = e
        .fake
        .audits
        .lock()
        .unwrap()
        .iter()
        .find(|a| a.0 == "ai.exec")
        .cloned()
        .unwrap();
    assert!(
        exec.2.contains("sensitif") && exec.2.contains("exit 0") && !exec.2.contains("hunter2")
    );
    // Layar: gema pembungkus disembunyikan, diganti perintah + catatan
    let tid = Env::line(&r, "tab_id");
    let sid = e.hub.find_tab(&e.ctx, &tid).unwrap();
    let screen = e.fake.screen_of(&sid);
    assert!(
        !screen.contains("printf"),
        "gema pembungkus tidak tampil: {screen:?}"
    );
    assert!(screen.contains("cat /var/www/.env  \x1b[2m# Claude Code"));
    // Perintah kedua memakai tab yang sama tanpa persiapan ulang
    let (r2, _) = e.run("uptime").await;
    assert_eq!(Env::line(&r2, "tab_id"), tid);
    assert_eq!(e.fake.agent_writes().len(), 3);
    // daftar_server menampilkan tab milik agen
    let (list, _) = e.call("daftar_server", json!({})).await;
    assert!(
        list.contains(&format!("tab_id: {tid} (dipakai agen)")),
        "{list}"
    );
    e.bridge.shutdown();
}

#[tokio::test]
async fn daftar_server_label_saja_dan_penanda() {
    let e = Env::new().await;
    let (r, err) = e.call("daftar_server", json!({})).await;
    assert!(!err);
    assert!(r.starts_with("4 server"));
    assert!(r.contains("web-01 · grup: produksi · tag: nginx · OS: Ubuntu 24.04"));
    assert!(r.contains("router · OS: MikroTik RouterOS 7 · tidak didukung agen"));
    assert!(r.contains("win-ps · milik Team: Ops"), "{r}");
    assert!(r.contains("server-a1b2c3"), "label kosong → nama aman: {r}");
    e.bridge.shutdown();
}

#[tokio::test]
async fn penolakan_kebijakan_tanpa_dialog() {
    let e = Env::new().await;
    let (r, err) = e.run("vim /etc/hosts").await;
    assert!(err && r.starts_with("status: ditolak_kebijakan"), "{r}");
    let (r, err) = e.run("ls\u{202e} -la").await;
    assert!(err && r.contains("tak terlihat"), "{r}");
    let (r, err) = e
        .call(
            "jalankan",
            json!({ "server": "router", "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(err && r.starts_with("status: tidak_didukung"), "{r}");
    let (r, err) = e
        .call(
            "jalankan",
            json!({ "server": "tidak-ada", "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(err && r.contains("tidak ada"));
    let (r, _) = e.call("jalankan", json!({ "perintah": "ls" })).await;
    assert!(r.contains("Isi parameter 'server'"));
    assert!(
        e.appr.asked.lock().unwrap().is_empty(),
        "tidak ada dialog persetujuan"
    );
    assert!(e.fake.opened.lock().unwrap().is_empty() && e.fake.agent_writes().is_empty());
    assert_eq!(
        e.fake
            .audit_kinds()
            .iter()
            .filter(|k| *k == "ai.denied")
            .count(),
        3
    );
    e.bridge.shutdown();
}

#[tokio::test]
async fn ditolak_atau_diedit_pengguna() {
    let e = Env::new().await;
    e.appr.answers.lock().unwrap().push_back(None);
    let (r, err) = e.run("rm -rf /var/www").await;
    assert!(err && r.starts_with("status: ditolak\n"), "{r}");
    assert_eq!(e.appr.asked.lock().unwrap()[0].class, AgentClass::Dangerous);
    assert!(e.fake.agent_writes().is_empty());
    // Diedit menjadi perintah interaktif → ditolak
    e.appr
        .answers
        .lock()
        .unwrap()
        .push_back(Some("nano x".into()));
    let (r, err) = e.run("ls").await;
    assert!(err && r.starts_with("status: ditolak_kebijakan"), "{r}");
    // Diedit menjadi perintah lain → dijalankan, kelas dinilai ulang, agen diberi tahu
    e.appr
        .answers
        .lock()
        .unwrap()
        .push_back(Some("df -h\r\n".into()));
    let (r, err) = e.run("du -sh /").await;
    assert!(!err, "{r}");
    assert!(r.contains(
        "catatan: pengguna mengedit perintah sebelum menyetujui; yang dijalankan:\ndf -h"
    ));
    assert_eq!(Env::line(&r, "kelas"), "baca-saja");
    e.bridge.shutdown();
}

#[tokio::test]
async fn perintah_13_baris_utuh_di_subshell_tanpa_catatan_diedit() {
    let e = Env::new().await;
    // Kiriman agen berakhiran baris baru + spasi di ujung baris; dialog mengembalikannya dengan CRLF
    let mut lines = vec!["set -e".to_string()];
    lines.extend((2..=13).map(|i| format!("echo baris{i}  ")));
    let cmd = format!("{}\n", lines.join("\n"));
    e.appr
        .answers
        .lock()
        .unwrap()
        .push_back(Some(lines.join("\r\n")));
    let (r, err) = e.run(&cmd).await;
    assert!(!err, "{r}");
    assert!(!r.contains("mengedit"), "bukan editan pengguna: {r}");
    let w = e.fake.agent_writes().last().cloned().unwrap();
    assert!(w.contains("; ( set -e\r"), "subshell: {}", w.replace('\r', "⏎"));
    for i in 2..=13 {
        assert!(w.contains(&format!("echo baris{i}")), "baris {i} hilang");
    }
    // Persiapan tab tetap di shell yang sama (export PAGER harus bertahan)
    let first = e.fake.agent_writes()[0].clone();
    assert!(first.contains("; { export PAGER=cat"), "persiapan: {}", first.replace('\r', "⏎"));
    // Kiriman dijalankan apa adanya bila tidak diedit (dialog default = teks agen)
    let (r, err) = e.run("echo  satu   \n").await;
    assert!(!err && !r.contains("mengedit"), "{r}");
    e.bridge.shutdown();
}

#[tokio::test]
async fn shell_non_posix_ditolak_setelah_persiapan_gagal() {
    let e = Env::new().await;
    let (r, err) = e
        .call(
            "jalankan",
            json!({ "server": "win-ps", "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(err && r.starts_with("status: tidak_didukung"), "{r}");
    assert_eq!(
        e.fake.agent_writes().len(),
        1,
        "hanya persiapan tab yang diketik"
    );
    // Gema yang disembunyikan dikembalikan ke layar
    let sid = e.fake.opened.lock().unwrap()[0].1.clone();
    assert!(
        e.fake.screen_of(&sid).contains("printf"),
        "gema dilepas: {:?}",
        e.fake.screen_of(&sid)
    );
    // Panggilan berikutnya langsung ditolak tanpa dialog
    let n = e.appr.asked.lock().unwrap().len();
    let (r, _) = e
        .call(
            "jalankan",
            json!({ "server": "win-ps", "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(r.starts_with("status: tidak_didukung"));
    assert_eq!(e.appr.asked.lock().unwrap().len(), n);
    let (list, _) = e.call("daftar_server", json!({})).await;
    assert!(list.contains("win-ps · tidak didukung agen"), "{list}");
    // Tab ditutup → diuji ulang
    e.hub.closed(&sid);
    let (list, _) = e.call("daftar_server", json!({})).await;
    assert!(!list.contains("win-ps · tidak didukung agen"));
    e.bridge.shutdown();
}

#[tokio::test]
async fn masih_berjalan_lalu_hasil_lewat_status_tab() {
    let e = Env::new().await;
    e.script("sleep 100", Script::Hang);
    let (r, err) = e.run("sleep 100").await;
    assert!(!err, "{r}");
    assert_eq!(Env::line(&r, "status"), "masih_berjalan");
    let tid = Env::line(&r, "tab_id");
    let (s, _) = e.call("status_tab", json!({ "tab_id": tid })).await;
    assert!(
        s.starts_with("status: bekerja") && s.contains("perintah_aktif: sleep 100"),
        "{s}"
    );
    // Tab sibuk: perintah lain ditolak
    let (b, err) = e
        .call(
            "jalankan",
            json!({ "tab_id": tid, "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(err && b.starts_with("status: sibuk"), "{b}");
    // Server menyelesaikan perintah
    let sid = e.hub.find_tab(&e.ctx, &tid).unwrap();
    let nonce = e.hub.tabs.lock().unwrap()[&sid]
        .current
        .as_ref()
        .unwrap()
        .nonce
        .clone();
    e.fake.out(
        &sid,
        &format!("selesai juga\r\n\x1b]133;D;0;{nonce}\x07{PROMPT}"),
    );
    let (s, _) = e.call("status_tab", json!({ "tab_id": tid })).await;
    assert!(
        s.starts_with("status: diam")
            && s.contains("hasil perintah terakhir")
            && s.contains("selesai juga"),
        "{s}"
    );
    let (s, _) = e.call("status_tab", json!({ "tab_id": tid })).await;
    assert!(
        !s.contains("hasil perintah terakhir"),
        "hasil hanya dilaporkan sekali"
    );
    e.bridge.shutdown();
}

#[tokio::test]
async fn menunggu_input_diberitahukan() {
    let e = Env::new().await;
    e.script(
        "apt upgrade",
        Script::Ask("Do you want to continue? [Y/n] "),
    );
    let (r, err) = e.call("jalankan", json!({ "server": "web-01", "perintah": "apt upgrade", "alasan": "x", "tunggu_dtk": 60 })).await;
    assert!(!err, "{r}");
    assert_eq!(Env::line(&r, "status"), "menunggu_input");
    assert!(r.contains("[Y/n]"));
    assert!(
        e.fake
            .flashes
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.contains("menunggu input"))
    );
    e.bridge.shutdown();
}

#[tokio::test]
async fn ambil_alih_ctrl_c_dan_kembalikan() {
    let e = Env::new().await;
    let (r, _) = e.run("uptime").await;
    let tid = Env::line(&r, "tab_id");
    let sid = e.hub.find_tab(&e.ctx, &tid).unwrap();
    // Balasan otomatis terminal saat tab diam bukan ketikan pengguna
    for reply in [
        "\x1b[1;1R",
        "\x1b[?1;2c",
        "\x1b[?25;1$y",
        "\x1b[I",
        "\x1b[O",
        "\x1b[0n",
    ] {
        e.hub.user_typed(&sid, reply.as_bytes());
        assert!(!e.hub.is_taken_over(&sid), "{reply:?}");
    }
    let (r, err) = e.run("uptime").await;
    assert!(!err, "{r}");
    // Balasan yang disusul ketikan tetap dihitung sebagai ketikan
    e.hub.user_typed(&sid, b"\x1b[Ils\r");
    assert!(e.hub.is_taken_over(&sid));
    e.hub.give_back(&sid);
    // Pengguna mengetik saat tab diam → ambil alih
    e.hub.user_typed(&sid, b"l");
    let (r, err) = e
        .call(
            "jalankan",
            json!({ "tab_id": tid, "perintah": "ls", "alasan": "x" }),
        )
        .await;
    assert!(err && r.starts_with("status: diambil_alih"), "{r}");
    e.hub.give_back(&sid);
    // Saat perintah berjalan: ketikan biasa = menjawab prompt, Ctrl+C = hentikan & ambil alih
    e.script("sleep 50", Script::Hang);
    let hub = e.hub.clone();
    let s2 = sid.clone();
    let typist = tokio::spawn(async move {
        while hub.tabs.lock().unwrap()[&s2].current.is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        hub.user_typed(&s2, b"y\r");
        assert!(
            hub.tabs.lock().unwrap()[&s2].current.is_some(),
            "jawaban prompt tidak membatalkan"
        );
        hub.user_typed(&s2, b"\x03");
    });
    let (r, _) = e
        .call(
            "jalankan",
            json!({ "tab_id": tid, "perintah": "sleep 50", "alasan": "x", "tunggu_dtk": 60 }),
        )
        .await;
    typist.await.unwrap();
    assert!(
        r.starts_with("status: Perintah dihentikan pengguna (Ctrl+C)."),
        "{r}"
    );
    let kinds = e.fake.audit_kinds();
    assert!(
        kinds.contains(&"ai.interrupt".into())
            && kinds.contains(&"ai.takeover".into())
            && kinds.contains(&"ai.release".into())
    );
    e.bridge.shutdown();
}

#[tokio::test]
async fn kill_switch_dan_tab_ditutup() {
    let e = Env::new().await;
    e.script("sleep 99", Script::Hang);
    let hub = e.hub.clone();
    let ctx = e.ctx.clone();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        hub.stop(&ctx, false);
    });
    let (r, _) = e
        .call(
            "jalankan",
            json!({ "server": "web-01", "perintah": "sleep 99", "alasan": "x", "tunggu_dtk": 60 }),
        )
        .await;
    stopper.await.unwrap();
    assert!(r.starts_with("status: Agen dihentikan pengguna."), "{r}");
    assert!(
        e.ctx.is_revoked() && e.hub.snapshot().is_empty() && e.hub.tabs.lock().unwrap().is_empty()
    );
    let (r, err) = e.run("ls").await;
    assert!(err && r.contains("dihentikan"));
    assert!(
        e.fake.agent_writes().iter().any(|w| w == "\u{3}"),
        "perintah aktif dihentikan dengan Ctrl+C"
    );
    assert!(e.fake.audit_kinds().contains(&"ai.kill".into()));

    // Menutup tab agen = kill switch
    let ctx2 = e.bridge.register("codex", "Codex");
    e.hub
        .add_agent(ctx2.clone(), Some("tab-codex".into()), None);
    e.hub.closed("tab-codex");
    assert!(ctx2.is_revoked());
    e.bridge.shutdown();
}

#[tokio::test]
async fn baca_layar_tersaring_dan_tab_agen_lain_ditolak() {
    let e = Env::new().await;
    e.script(
        "cat token",
        Script::Out("token: ghp_abcdefghijklmnopqrstuvwxyz0123456789\r\n", 0),
    );
    let (r, _) = e.run("cat token").await;
    let tid = Env::line(&r, "tab_id");
    let (s, err) = e
        .call("baca_layar", json!({ "tab_id": tid, "baris": 10 }))
        .await;
    assert!(
        !err && s.contains("token:") && !s.contains("ghp_abc"),
        "{s}"
    );
    let other = e.bridge.register("codex", "Codex");
    e.hub.add_agent(other.clone(), None, None);
    let (s, err) = e
        .hub
        .call_tool(other, "baca_layar", json!({ "tab_id": tid }))
        .await;
    assert!(err && s.contains("bukan milik agen ini"), "{s}");
    e.bridge.shutdown();
}

#[test]
fn id_tab_pendek() {
    assert_eq!(tab_id("3F2504E0-4F89-11D3-9A0C-0305E82C3301"), "t3f2504");
}

/// Rantai sungguhan: PTY lokal (seperti tab agen) → biner `goshell-bridge` turunannya → socket → hub. Dilewati bila
/// `GOSHELL_BRIDGE_BIN` kosong.
#[tokio::test]
async fn tab_agen_pty_sungguhan_memanggil_alat_lewat_bridge() {
    let Some(bin) = std::env::var_os("GOSHELL_BRIDGE_BIN") else {
        eprintln!("GOSHELL_BRIDGE_BIN kosong — dilewati");
        return;
    };
    let e = Env::new().await;
    let ctx = e.bridge.register("claude", "Claude Code");
    e.hub.add_agent(ctx.clone(), Some("tab-pty".into()), None);
    let env = vec![
        ("GOSHELL_BRIDGE_PIPE".to_string(), e.bridge.socket_path().to_string_lossy().into_owned()),
        ("GOSHELL_BRIDGE_TOKEN".to_string(), ctx.token.clone()),
        ("GOSHELL_BRIDGE_AGENT".to_string(), "claude".to_string()),
        ("BRIDGE".to_string(), bin.to_string_lossy().into_owned()),
    ];
    let cwd = tempfile::tempdir().unwrap();
    let (term, mut events) = crate::local::LocalTerminal::open_command(
        "/bin/sh",
        &["-c".into(), "\"$BRIDGE\" call daftar_server; echo SELESAI-$?; pwd".into()],
        &env,
        Some(cwd.path()),
        120,
        40,
    )
    .unwrap();
    ctx.set_root_pid(term.pid());
    let mut out = Vec::new();
    while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(10), events.recv()).await {
        match ev {
            goshell_core::ShellEvent::Data(d) => out.extend(d),
            goshell_core::ShellEvent::Closed { .. } => break,
        }
    }
    let out = String::from_utf8_lossy(&out);
    assert!(out.contains("4 server") && out.contains("web-01"), "{out}");
    assert!(out.contains("SELESAI-0"), "{out}");
    assert!(out.contains(&cwd.path().to_string_lossy().into_owned()), "folder kerja agen: {out}");
    e.bridge.shutdown();
}

#[tokio::test]
async fn skrinsut_daftar_ambil_dan_potret_tab_milik_agen() {
    use super::super::hub_shots::ShotRow;
    let e = Env::new().await;
    let row = |id: &str, menu: &str, text: Option<&str>| ShotRow {
        id: id.into(),
        meta: goshell_core::ShotMeta {
            v: 1,
            time: format!("2026-12-{}T{}:{}:00.000+08:00", &id[6..8], &id[9..11], &id[11..13]),
            menu: menu.into(),
            source: "terminal".into(),
            server: Some("web-01".into()),
            text: text.map(Into::into),
            width: 640,
            height: 480,
            ..Default::default()
        },
    };
    *e.fake.shots.lock().unwrap() = vec![
        row("20261214-101500", "Terminal", Some("$ cat .env\nDB_PASSWORD=hunter2")),
        row("20261215-090000", "Database", None),
    ];

    // Daftar: tanpa persetujuan, terbaru dulu, tanpa teks
    let (r, err) = e.call("daftar_skrinsut", json!({})).await;
    assert!(!err, "{r}");
    assert!(r.starts_with("2 skrinsut cocok:"), "{r}");
    assert!(r.find("20261215-090000").unwrap() < r.find("20261214-101500").unwrap());
    assert!(!r.contains("hunter2"));
    assert!(e.appr.asked.lock().unwrap().is_empty());

    // Ambil: id tidak dikenal ditolak tanpa bertanya
    let (r, err) = e.call("ambil_skrinsut", json!({"id": ["x"], "alasan": "laporan"})).await;
    assert!(err && r.contains("Id tidak dikenal: x"), "{r}");

    // Ditolak pengguna
    e.appr.answers.lock().unwrap().push_back(None);
    let (r, err) = e.call("ambil_skrinsut", json!({"id": ["20261214-101500"], "alasan": "laporan"})).await;
    assert!(err && r.contains("menolak"), "{r}");

    // Disetujui: PNG ditulis ke folder agen, teks tersaring, kartu persetujuan jenis skrinsut
    e.appr.answers.lock().unwrap().push_back(Some("ok".into()));
    let (r, err) = e.call("ambil_skrinsut", json!({"id": "20261214-101500", "alasan": "laporan"})).await;
    assert!(!err, "{r}");
    let path = Env::line(&r, "path");
    assert_eq!(std::fs::read(&path).unwrap(), b"PNG-20261214-101500");
    assert!(r.contains("DB_PASSWORD=") && !r.contains("hunter2"), "{r}");
    {
        let asked = e.appr.asked.lock().unwrap();
        let last = asked.last().unwrap();
        assert_eq!(last.shots.as_ref().unwrap().len(), 1);
        assert!(last.title.as_deref().unwrap().contains("1 skrinsut"));
        assert!(last.warning.as_deref().unwrap().contains("tanpa enkripsi"));
    }

    // Potret tab: hanya tab milik agen
    let (r, err) = e.call("skrinsut_terminal", json!({"tab_id": "t000000", "alasan": "bukti"})).await;
    assert!(err && r.contains("bukan milik agen"), "{r}");
    let (r, err) = e.run("uptime").await;
    assert!(!err, "{r}");
    let tid = Env::line(&r, "tab_id");
    e.appr.answers.lock().unwrap().push_back(Some("ok".into()));
    let (r, err) = e
        .call("skrinsut_terminal", json!({"tab_id": tid, "alasan": "bukti", "catatan": "sesudah restart"}))
        .await;
    assert!(!err, "{r}");
    assert!(r.starts_with("Skrinsut 20261215-100000 tersimpan"), "{r}");
    assert_eq!(std::fs::read(Env::line(&r, "path")).unwrap(), b"PNG-AGEN");
    assert!(!r.contains("hunter2"), "{r}");

    let audits: Vec<(String, bool)> = e
        .fake
        .audits
        .lock()
        .unwrap()
        .iter()
        .filter(|a| a.0.starts_with("ai.screenshot"))
        .map(|a| (a.0.clone(), a.3))
        .collect();
    assert_eq!(
        audits,
        [
            ("ai.screenshot.list".to_string(), true),
            ("ai.screenshot.read".into(), false),
            ("ai.screenshot.read".into(), true),
            ("ai.screenshot.take".into(), true),
        ]
    );
}

#[tokio::test]
async fn host_sama_di_dua_team_satu_server_bagi_agen() {
    let team = |id: &str, src: &str, rank: i32| HostInfo {
        id: id.into(),
        label: "web-01".into(),
        os: Some("Debian 12".into()),
        team: true,
        copy_key: "SAMA".into(),
        source: src.into(),
        rank,
        updated_at: 1,
        ..Default::default()
    };
    let e = Env::with(vec![
        team("ta", "Team A", 3),
        team("tb", "Team B", 2),
        // Label sama, isi berbeda → entri terpisah dengan akhiran sumber
        HostInfo {
            id: "p1".into(),
            label: "web-01".into(),
            copy_key: "LAIN".into(),
            source: super::super::servers::PERSONAL.into(),
            ..Default::default()
        },
    ])
    .await;
    let (r, err) = e.call("daftar_server", json!({})).await;
    assert!(!err);
    assert!(r.starts_with("2 server"), "{r}");
    assert!(r.contains("- web-01 (Pribadi)\n"), "{r}");
    assert!(r.contains("- web-01 (Team B, Team A) · OS: Debian 12 · milik Team: Team B, Team A"), "{r}");

    // Dijalankan lewat salinan utama (team yang dikelola), lalu tab itu dipakai ulang
    let srv = "web-01 (team b, team a)";
    let args = |cmd: &str| json!({ "server": srv, "perintah": cmd, "alasan": "cek", "tunggu_dtk": 5 });
    let (r1, err) = e.call("jalankan", args("uptime")).await;
    assert!(!err, "{r1}");
    assert_eq!(e.appr.asked.lock().unwrap()[0].server, "web-01 (Team B, Team A)");
    let (r2, err) = e.call("jalankan", args("whoami")).await;
    assert!(!err, "{r2}");
    assert_eq!(Env::line(&r1, "tab_id"), Env::line(&r2, "tab_id"));
    let opened = e.fake.opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0, "tb");
    let (list, _) = e.call("daftar_server", json!({})).await;
    assert!(list.contains("milik Team: Team B, Team A · tersambung · tab_id: "), "{list}");
    e.bridge.shutdown();
}
