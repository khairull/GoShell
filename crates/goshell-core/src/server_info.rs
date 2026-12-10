//! Detail server (OS, CPU, RAM, storage, uptime) lewat satu perintah shell di koneksi SSH terpisah.

use std::time::Duration;

use russh::ChannelMsg;

use crate::CoreError;
use crate::ssh::{self, SshTarget};

/// Satu partisi / filesystem.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DiskInfo {
    pub mount: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
}

/// Spesifikasi & pemakaian server.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct ServerInfo {
    pub hostname: String,
    /// mis. "Ubuntu 24.04.1 LTS" atau "macOS 15.2"
    pub os: String,
    /// mis. "Linux 6.8.0-45-generic"
    pub kernel: String,
    pub arch: String,
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub mem_total_bytes: u64,
    pub mem_used_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub disks: Vec<DiskInfo>,
    pub uptime_secs: Option<u64>,
    /// Load average 1/5/15 menit, mis. "0.12 0.08 0.05"
    pub load: String,
}

/// Skrip POSIX sh: keluaran `kunci=nilai` per baris. Linux lewat /proc, macOS lewat sysctl.
pub(crate) const SCRIPT: &str = r#"export LC_ALL=C
echo "hostname=$(uname -n 2>/dev/null)"
if [ -r /etc/os-release ]; then . /etc/os-release; echo "os=${PRETTY_NAME:-$NAME $VERSION}";
elif command -v sw_vers >/dev/null 2>&1; then echo "os=$(sw_vers -productName) $(sw_vers -productVersion)";
else echo "os=$(uname -s)"; fi
echo "kernel=$(uname -sr)"
echo "arch=$(uname -m)"
if [ -r /proc/cpuinfo ]; then
  m=$(grep -m1 -i -E '^(model name|hardware|cpu model)' /proc/cpuinfo | cut -d: -f2- | sed 's/^ *//')
  [ -z "$m" ] && command -v lscpu >/dev/null 2>&1 && m=$(lscpu | grep -m1 'Model name' | cut -d: -f2- | sed 's/^ *//')
  [ -z "$m" ] && [ -r /sys/firmware/devicetree/base/model ] && m=$(tr -d '\0' < /sys/firmware/devicetree/base/model)
  echo "cpu=$m"
  echo "cores=$(grep -c '^processor' /proc/cpuinfo)"
else
  echo "cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null)"
  echo "cores=$(sysctl -n hw.ncpu 2>/dev/null)"
fi
if [ -r /proc/meminfo ]; then
  awk '/^MemTotal:/{t=$2} /^MemAvailable:/{a=$2} /^MemFree:/{f=$2} /^SwapTotal:/{st=$2} /^SwapFree:/{sf=$2}
       END{ if (a=="") a=f; printf "mem_total=%.0f\nmem_used=%.0f\nswap_total=%.0f\nswap_used=%.0f\n", t*1024, (t-a)*1024, st*1024, (st-sf)*1024 }' /proc/meminfo
else
  echo "mem_total=$(sysctl -n hw.memsize 2>/dev/null)"
  ps=$(sysctl -n hw.pagesize 2>/dev/null)
  vm_stat 2>/dev/null | awk -v ps="$ps" '/Pages active/{a=$3} /Pages wired/{w=$4} /occupied by compressor/{c=$5} END{gsub(/\./,"",a);gsub(/\./,"",w);gsub(/\./,"",c); printf "mem_used=%.0f\n", (a+w+c)*ps}'
fi
if [ -r /proc/uptime ]; then echo "uptime=$(cut -d. -f1 /proc/uptime)";
else b=$(sysctl -n kern.boottime 2>/dev/null | sed -n 's/^{ sec = \([0-9]*\),.*/\1/p'); [ -n "$b" ] && echo "uptime=$(( $(date +%s) - b ))"; fi
if [ -r /proc/loadavg ]; then echo "load=$(cut -d' ' -f1-3 /proc/loadavg)"; else echo "load=$(sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | sed 's/^ *//;s/ *$//')"; fi
df -P -k 2>/dev/null | awk 'NR>1 && $2>0 && $1 !~ /^(tmpfs|devtmpfs|overlay|udev|none|shm|map|devfs|run|efivarfs)/ && $6 !~ /^\/(dev|proc|sys|run|snap|etc|boot\/efi|System\/Volumes\/(VM|Preboot|Update|xarts|iSCPreboot|Hardware)|Library\/Developer|Volumes\/dmg|private\/var\/folders)/ && $6 !~ /OrbStack/ {printf "disk=%s|%.0f|%.0f\n", $6, $2*1024, $3*1024}'
"#;

/// Sampel ringan untuk grafik (diambil berkala).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct ServerSample {
    /// Pemakaian CPU 0–100 (rata-rata semua core).
    pub cpu_percent: f32,
    pub mem_total_bytes: u64,
    pub mem_used_bytes: u64,
    pub load1: f32,
    /// Total byte diterima/dikirim semua interface (kecuali loopback) sejak boot; selisih antar sampel = kecepatan.
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
}

/// Skrip sampel: CPU dari selisih /proc/stat (0,5 detik), RAM, load, dan counter jaringan.
pub(crate) const SAMPLE_SCRIPT: &str = r#"export LC_ALL=C
if [ -r /proc/stat ]; then
  read c a b d e f g h i r < /proc/stat; sleep 0.5; read c a2 b2 d2 e2 f2 g2 h2 i2 r < /proc/stat
  idle=$(( (e2 + f2) - (e + f) )); total=$(( (a2+b2+d2+e2+f2+g2+h2+i2) - (a+b+d+e+f+g+h+i) ))
  [ "$total" -gt 0 ] && echo "cpu=$(( 1000 * (total - idle) / total ))" || echo "cpu=0"
else
  n=$(sysctl -n hw.ncpu 2>/dev/null); ps -A -o %cpu= 2>/dev/null | awk -v n="${n:-1}" '{s+=$1} END{printf "cpu=%.0f\n", s*10/n}'
fi
if [ -r /proc/meminfo ]; then
  awk '/^MemTotal:/{t=$2} /^MemAvailable:/{a=$2} /^MemFree:/{f=$2} END{ if (a=="") a=f; printf "mem_total=%.0f\nmem_used=%.0f\n", t*1024, (t-a)*1024 }' /proc/meminfo
else
  echo "mem_total=$(sysctl -n hw.memsize 2>/dev/null)"
  ps=$(sysctl -n hw.pagesize 2>/dev/null)
  vm_stat 2>/dev/null | awk -v ps="$ps" '/Pages active/{a=$3} /Pages wired/{w=$4} /occupied by compressor/{c=$5} END{gsub(/\./,"",a);gsub(/\./,"",w);gsub(/\./,"",c); printf "mem_used=%.0f\n", (a+w+c)*ps}'
fi
if [ -r /proc/loadavg ]; then echo "load=$(cut -d' ' -f1 /proc/loadavg)"; else echo "load=$(sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | awk '{print $1}')"; fi
if [ -r /proc/net/dev ]; then
  awk -F'[: ]+' 'NR>2 { i=($1==""?2:1); if ($i!="lo") { rx+=$(i+1); tx+=$(i+9) } } END{printf "rx=%.0f\ntx=%.0f\n", rx, tx}' /proc/net/dev
else
  netstat -ib 2>/dev/null | awk '$1!~/^lo/ && $3~/Link/ {rx+=$7; tx+=$10} END{printf "rx=%.0f\ntx=%.0f\n", rx, tx}'
fi
"#;

pub(crate) fn parse_sample(out: &str) -> ServerSample {
    let mut s = ServerSample::default();
    let num = |v: &str| {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| x.max(0.0))
            .unwrap_or(0.0)
    };
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "cpu" => s.cpu_percent = (num(v) / 10.0).min(100.0) as f32,
            "mem_total" => s.mem_total_bytes = num(v) as u64,
            "mem_used" => s.mem_used_bytes = num(v) as u64,
            "load" => s.load1 = num(v) as f32,
            "rx" => s.net_rx_bytes = num(v) as u64,
            "tx" => s.net_tx_bytes = num(v) as u64,
            _ => {}
        }
    }
    s
}

/// Ubah keluaran skrip menjadi [`ServerInfo`].
pub(crate) fn parse(out: &str) -> ServerInfo {
    let mut s = ServerInfo::default();
    let num = |v: &str| {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| x.max(0.0) as u64)
            .unwrap_or(0)
    };
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k {
            "hostname" => s.hostname = v.into(),
            "os" => s.os = v.trim_matches('"').into(),
            "kernel" => s.kernel = v.into(),
            "arch" => s.arch = v.into(),
            "cpu" => s.cpu_model = v.split_whitespace().collect::<Vec<_>>().join(" "),
            "cores" => s.cpu_cores = num(v) as u32,
            "mem_total" => s.mem_total_bytes = num(v),
            "mem_used" => s.mem_used_bytes = num(v),
            "swap_total" => s.swap_total_bytes = num(v),
            "swap_used" => s.swap_used_bytes = num(v),
            "uptime" => s.uptime_secs = v.parse().ok(),
            "load" => s.load = v.split_whitespace().take(3).collect::<Vec<_>>().join(" "),
            "disk" => {
                let p: Vec<&str> = v.rsplitn(3, '|').collect();
                if p.len() == 3 {
                    let d = DiskInfo {
                        mount: p[2].into(),
                        total_bytes: num(p[1]),
                        used_bytes: num(p[0]),
                    };
                    if !s.disks.iter().any(|x| x.mount == d.mount) {
                        s.disks.push(d);
                    }
                }
            }
            _ => {}
        }
    }
    // macOS: "/" hanya volume sistem yang disegel; pemakaian sebenarnya ada di volume Data
    if let Some(data) = s
        .disks
        .iter()
        .position(|d| d.mount == "/System/Volumes/Data")
    {
        let d = s.disks.remove(data);
        if let Some(root) = s.disks.iter_mut().find(|x| x.mount == "/") {
            root.used_bytes = root
                .used_bytes
                .saturating_add(d.used_bytes)
                .min(root.total_bytes);
        }
    }
    // Root dulu, lalu partisi terbesar
    s.disks.sort_by(|a, b| {
        (b.mount == "/")
            .cmp(&(a.mount == "/"))
            .then(b.total_bytes.cmp(&a.total_bytes))
    });
    s.disks.truncate(6);
    s
}

/// Koneksi SSH yang tetap terbuka untuk panel Info server: info lengkap sekali, lalu sampel berkala untuk grafik.
pub struct ServerMonitor {
    handle: tokio::sync::Mutex<Option<russh::client::Handle<ssh::Client>>>,
}

impl ServerMonitor {
    async fn exec(&self, script: &str) -> Result<String, CoreError> {
        self.exec_for(script, 20).await
    }

    async fn exec_for(&self, script: &str, secs: u64) -> Result<String, CoreError> {
        let guard = self.handle.lock().await;
        let Some(h) = guard.as_ref() else {
            return Err(CoreError::Ssh {
                msg: "koneksi info server sudah ditutup".into(),
            });
        };
        let run = async {
            let mut ch = h
                .channel_open_session()
                .await
                .map_err(|e| CoreError::Ssh { msg: e.to_string() })?;
            ch.exec(true, script)
                .await
                .map_err(|e| CoreError::Ssh { msg: e.to_string() })?;
            let mut out = Vec::new();
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::Data { data } => out.extend_from_slice(&data),
                    ChannelMsg::Eof | ChannelMsg::Close => break,
                    _ => {}
                }
            }
            Ok::<_, CoreError>(String::from_utf8_lossy(&out).into_owned())
        };
        tokio::time::timeout(Duration::from_secs(secs), run)
            .await
            .map_err(|_| CoreError::Ssh {
                msg: format!("server tidak menjawab ({secs} detik)"),
            })?
    }
}

impl ServerMonitor {
    /// Sambung ke host (password/key/agent/proxy sesuai target).
    pub async fn connect(target: SshTarget) -> Result<std::sync::Arc<Self>, CoreError> {
        let handle = ssh::connect(&target).await?;
        Ok(std::sync::Arc::new(Self {
            handle: tokio::sync::Mutex::new(Some(handle)),
        }))
    }

    /// Spesifikasi lengkap: OS, CPU, RAM, storage, uptime.
    pub async fn info(&self) -> Result<ServerInfo, CoreError> {
        let info = parse(&self.exec(SCRIPT).await?);
        if info.kernel.is_empty() && info.os.is_empty() {
            return Err(CoreError::Ssh {
                msg: "server tidak mengembalikan info (shell bukan POSIX?)".into(),
            });
        }
        Ok(info)
    }

    /// Sampel ringan untuk grafik (sekitar 0,5 detik di server).
    pub async fn sample(&self) -> Result<ServerSample, CoreError> {
        Ok(parse_sample(&self.exec(SAMPLE_SCRIPT).await?))
    }

    pub async fn close(&self) {
        if let Some(h) = self.handle.lock().await.take() {
            let _ = h
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
        }
    }
}

/// Hasil pengecekan paket yang dapat diperbarui pada satu server.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ServerUpdateInfo {
    /// Manajer paket yang terdeteksi: `apt`, `dnf`, `yum`, `apk`, `zypper`, `pacman`, `xbps`, `pkg` (FreeBSD),
    /// atau kosong bila sistem tidak didukung.
    pub manager: String,
    /// Jumlah total paket yang memiliki pembaruan.
    pub total: u32,
    /// Jumlah pembaruan keamanan (apt: repo `-security`; dnf/yum: updateinfo; zypper: patch kategori security).
    pub security: u32,
    /// Contoh daftar nama paket (maks. 30 item) untuk tooltip / pratinjau.
    pub packages: Vec<String>,
    /// `true` jika server perlu reboot (Debian/Ubuntu, `needs-restarting -r`, `zypper needs-rebooting`,
    /// atau modul kernel yang sedang berjalan sudah terhapus).
    pub reboot_required: bool,
    /// Umur data daftar paket di server (detik), bila diketahui. 0 = baru diambil dari repo saat pengecekan.
    pub cache_age_secs: Option<u64>,
    /// `true` bila daftar paket kemungkinan basi (cache repo tua / tidak ada dan tidak bisa diperbarui tanpa root),
    /// sehingga "0 update" belum tentu berarti sudah terbaru.
    pub stale: bool,
    /// Pesan galat manajer paket (mis. repo tidak bisa diakses). Kosong bila tidak ada.
    pub error: String,
}

/// Cache daftar paket dianggap basi setelah 2 hari.
const STALE_SECS: u64 = 2 * 24 * 3600;
/// Batas waktu pengecekan update per server: dnf/yum bisa perlu mengunduh metadata repo.
const UPDATES_TIMEOUT_SECS: u64 = 170;

/// Skrip POSIX sh, baca-saja dan tanpa sudo. Keluaran `kunci=nilai`:
/// `mgr`, `pkg` (paket), `sec` (paket keamanan, apt), `secn` (jumlah keamanan), `age` (umur cache, detik; -1 = tidak ada),
/// `reboot`, `err`.
const UPDATES_SCRIPT: &str = r#"export LC_ALL=C
now=$(date +%s)
mt() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null; }
age() {
  best=0
  for f in "$@"; do
    [ -e "$f" ] || continue
    m=$(mt "$f"); [ -n "$m" ] && [ "$m" -gt "$best" ] && best=$m
  done
  if [ "$best" -gt 0 ]; then echo "age=$((now - best))"; else echo "age=-1"; fi
}
T() { s=$1; shift; if command -v timeout >/dev/null 2>&1; then timeout "$s" "$@"; else "$@"; fi; }
first() { ls -t "$@" 2>/dev/null | head -n 1; }
rb=0
[ -f /var/run/reboot-required ] && rb=1
[ -f /run/reboot-needed ] && rb=1
incont=0
{ [ -f /.dockerenv ] || [ -f /run/.containerenv ]; } && incont=1
k=$(uname -r 2>/dev/null)
if [ "$incont" = 0 ] && [ "$(uname -s)" = Linux ] && [ -n "$(ls /lib/modules 2>/dev/null)" ] \
   && [ ! -d "/lib/modules/$k" ] && [ ! -d "/usr/lib/modules/$k" ]; then rb=1; fi
DNFAWK='
  $1 ~ /^Obsoleting/ { stop = 1 }
  stop { next }
  NF == 1 && $1 ~ /\./ { held = $1; next }
  held != "" && NF == 2 { n = held; held = ""; sub(/\.[^.]+$/, "", n); print "pkg=" n; next }
  NF >= 3 && $1 ~ /\./ && $2 ~ /[0-9]/ { n = $1; held = ""; sub(/\.[^.]+$/, "", n); print "pkg=" n }'
if command -v apt-get >/dev/null 2>&1 && command -v apt >/dev/null 2>&1; then
  echo "mgr=apt"
  age /var/lib/apt/lists /var/lib/apt/periodic/update-success-stamp
  apt list --upgradable 2>/dev/null | tail -n +2 | while IFS= read -r l; do
    [ -z "$l" ] && continue
    pkg="${l%%/*}"
    case "$l" in *-security*) echo "sec=$pkg" ;; *) echo "pkg=$pkg" ;; esac
  done
elif command -v dnf >/dev/null 2>&1 || command -v yum >/dev/null 2>&1; then
  if command -v dnf >/dev/null 2>&1; then m=dnf; else m=yum; fi
  echo "mgr=$m"
  # 1) cache sistem (diperbarui otomatis oleh dnf-makecache), cepat dan bisa dibaca user biasa
  out=$(T 25 $m -q -C check-update 2>&1); rc=$?
  if [ "$rc" = 0 ] || [ "$rc" = 100 ]; then
    age "$(first /var/cache/dnf/*/repodata/repomd.xml /var/cache/yum/*/*/*/repomd.xml /var/cache/libdnf5/*/repodata/repomd.xml)"
    cflag=-C
  else
    # 2) unduh metadata repo ke cache milik user
    out=$(T 80 $m -q check-update 2>&1); rc=$?
    cflag=
    { [ "$rc" = 0 ] || [ "$rc" = 100 ]; } && echo "age=0"
  fi
  if [ "$rc" = 0 ] || [ "$rc" = 100 ]; then
    echo "$out" | awk "$DNFAWK"
    if [ "$m" = dnf ]; then
      sn=$(T 25 dnf -q $cflag updateinfo list --security --updates 2>/dev/null | awk 'NF >= 3 { print $3 }' | sort -u | wc -l)
      [ "$sn" -gt 0 ] 2>/dev/null || sn=$(T 25 dnf -q $cflag advisory list --security --updates 2>/dev/null | awk 'NF >= 3 { print $3 }' | sort -u | wc -l)
    else
      sn=$(T 25 yum -q $cflag updateinfo list security updates 2>/dev/null | awk 'NF >= 3 { print $3 }' | sort -u | wc -l)
    fi
    echo "secn=$sn"
  else
    echo "err=$(echo "$out" | grep -i -m 1 -E 'error|fail|cannot|tidak' | cut -c 1-200)"
  fi
  if command -v needs-restarting >/dev/null 2>&1; then
    T 20 needs-restarting -r >/dev/null 2>&1; [ $? = 1 ] && rb=1
  fi
elif command -v apk >/dev/null 2>&1; then
  echo "mgr=apk"
  age "$(first /var/cache/apk/APKINDEX* /etc/apk/cache/APKINDEX*)"
  apk list -u 2>/dev/null | awk '{ n = $1; sub(/-[0-9][^-]*-r[0-9]+$/, "", n); print "pkg=" n }'
elif command -v zypper >/dev/null 2>&1; then
  echo "mgr=zypper"
  age /var/cache/zypp/raw /var/cache/zypp/solv
  T 90 zypper -q --non-interactive --no-refresh lu 2>/dev/null \
    | awk -F'|' 'NF >= 5 { n = $3; gsub(/^ +| +$/, "", n); if (n != "" && n != "Name") print "pkg=" n }'
  echo "secn=$(T 60 zypper -q --non-interactive --no-refresh lp --category security 2>/dev/null \
    | awk -F'|' 'NF >= 5 { c3 = $3; gsub(/ /, "", c3); if (c3 == "security") c++ } END { print c + 0 }')"
  T 20 zypper -q needs-rebooting >/dev/null 2>&1; [ $? = 102 ] && rb=1
elif command -v pacman >/dev/null 2>&1; then
  echo "mgr=pacman"
  done_=0
  if command -v checkupdates >/dev/null 2>&1; then
    out=$(T 90 checkupdates 2>/dev/null); rc=$?
    # checkupdates: 0 = ada update, 2 = tidak ada update, 1 = gagal
    if [ "$rc" = 0 ] || [ "$rc" = 2 ]; then
      echo "age=0"; echo "$out" | awk 'NF { print "pkg=" $1 }'; done_=1
    fi
  fi
  if [ "$done_" = 0 ]; then
    age "$(first /var/lib/pacman/sync/*.db)"
    pacman -Qu 2>/dev/null | awk 'NF { print "pkg=" $1 }'
  fi
elif command -v xbps-install >/dev/null 2>&1; then
  echo "mgr=xbps"
  out=$(T 90 xbps-install -Mun 2>/dev/null); rc=$?
  if [ "$rc" = 0 ] || [ -n "$out" ]; then
    echo "age=0"
    echo "$out" | awk 'NF >= 2 && ($2 == "update" || $2 == "install") { n = $1; sub(/-[^-]*_[0-9]+$/, "", n); print "pkg=" n }'
  else
    echo "err=xbps-install -Mun gagal (repo tidak dapat dijangkau?)"
  fi
elif [ "$(uname -s)" = FreeBSD ] && command -v pkg >/dev/null 2>&1; then
  echo "mgr=pkg"
  age "$(first /var/db/pkg/repos/*/db /var/db/pkg/repo-*.sqlite)"
  T 60 pkg version -vRUL= 2>/dev/null | awk '$2 == "<" { n = $1; sub(/-[^-]+$/, "", n); print "pkg=" n }'
fi
echo "reboot=$rb"
"#;

pub(crate) fn parse_updates(out: &str) -> ServerUpdateInfo {
    let mut info = ServerUpdateInfo::default();
    let mut secn: u32 = 0;
    let mut age: Option<i64> = None;
    let mut seen = std::collections::HashSet::new();
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k {
            "mgr" => info.manager = v.into(),
            // Beberapa sumber deteksi reboot: cukup satu yang menyatakan perlu
            "reboot" => info.reboot_required |= v == "1",
            "age" => age = v.parse::<i64>().ok(),
            "secn" => secn = secn.max(v.parse().unwrap_or(0)),
            "err" if !v.is_empty() => info.error = v.chars().take(200).collect(),
            "sec" | "pkg" if !v.is_empty() => {
                if !seen.insert(v.to_string()) {
                    continue; // paket sama dari dua repo / dua arsitektur
                }
                info.total += 1;
                let sec = k == "sec";
                if sec {
                    info.security += 1;
                }
                if info.packages.len() < 30 {
                    info.packages.push(if sec {
                        format!("{v} (security)")
                    } else {
                        v.to_string()
                    });
                }
            }
            _ => {}
        }
    }
    info.security = info.security.max(secn).min(info.total.max(info.security));
    match age {
        Some(a) if a >= 0 => {
            info.cache_age_secs = Some(a as u64);
            info.stale = a as u64 > STALE_SECS;
        }
        // Manajer yang melaporkan umur cache tetapi cache-nya tidak ada: daftar paket tidak bisa dipercaya
        Some(_) => info.stale = true,
        None => {}
    }
    info
}

/// Periksa daftar pembaruan paket pada satu server (tanpa `sudo`, baca-saja).
pub async fn check_server_updates(target: SshTarget) -> Result<ServerUpdateInfo, CoreError> {
    let mon = ServerMonitor::connect(target).await?;
    let res = mon.exec_for(UPDATES_SCRIPT, UPDATES_TIMEOUT_SECS).await;
    mon.close().await;
    Ok(parse_updates(&res?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_output() {
        let out = "hostname=web-1\nos=Ubuntu 24.04.1 LTS\nkernel=Linux 6.8.0-45-generic\narch=x86_64\n\
                   cpu=Intel(R) Xeon(R)   CPU @ 2.20GHz\ncores=4\nmem_total=8340000768\nmem_used=2100000000\n\
                   swap_total=0\nswap_used=0\nuptime=93784\nload=0.12 0.08 0.05\n\
                   disk=/boot|1000000000|200000000\ndisk=/|80000000000|31000000000\ndisk=/data|500000000000|1000\n";
        let s = parse(out);
        assert_eq!(s.os, "Ubuntu 24.04.1 LTS");
        assert_eq!(s.cpu_model, "Intel(R) Xeon(R) CPU @ 2.20GHz");
        assert_eq!(s.cpu_cores, 4);
        assert_eq!(s.uptime_secs, Some(93784));
        assert_eq!(s.disks[0].mount, "/");
        assert_eq!(s.disks[1].mount, "/data");
        assert_eq!(s.disks[0].used_bytes, 31000000000);
    }

    #[test]
    fn parses_sample_and_macos_data_volume() {
        let s = parse_sample("cpu=473\nmem_total=1000\nmem_used=250\nload=0.42\nrx=123\ntx=456\n");
        assert!((s.cpu_percent - 47.3).abs() < 0.01);
        assert_eq!(
            (s.mem_used_bytes, s.net_rx_bytes, s.net_tx_bytes),
            (250, 123, 456)
        );
        let i =
            parse("os=macOS 15\nkernel=Darwin\ndisk=/|500|13\ndisk=/System/Volumes/Data|500|400\n");
        assert_eq!(i.disks.len(), 1);
        assert_eq!(i.disks[0].used_bytes, 413);
    }

    #[test]
    fn updates_apt_security_and_age() {
        let u = parse_updates("mgr=apt\nage=3600\nsec=openssl\npkg=curl\npkg=curl\nreboot=0\n");
        assert_eq!((u.manager.as_str(), u.total, u.security), ("apt", 2, 1));
        assert_eq!(u.cache_age_secs, Some(3600));
        assert!(!u.stale && !u.reboot_required && u.error.is_empty());
        assert_eq!(
            u.packages,
            vec!["openssl (security)".to_string(), "curl".into()]
        );
    }

    #[test]
    fn updates_dnf_security_count_and_reboot_any_source() {
        let u = parse_updates(
            "mgr=dnf\nage=0\npkg=kernel-core\npkg=openssl-libs\npkg=vim-common\nsecn=2\nreboot=1\nreboot=0\n",
        );
        assert_eq!((u.total, u.security), (3, 2));
        assert!(
            u.reboot_required,
            "satu sumber yang menyatakan reboot sudah cukup"
        );
        // secn tidak boleh melebihi jumlah paket
        assert_eq!(parse_updates("mgr=dnf\nage=0\npkg=a\nsecn=9\n").security, 1);
    }

    #[test]
    fn updates_error_stale_and_unsupported() {
        let e = parse_updates(
            "mgr=dnf\nage=0\nerr=Error: Failed to download metadata for repo 'baseos'\nreboot=0\n",
        );
        assert_eq!(e.total, 0);
        assert!(e.error.starts_with("Error: Failed"));
        let s = parse_updates("mgr=apk\nage=-1\nreboot=0\n");
        assert!(
            s.stale && s.cache_age_secs.is_none(),
            "cache apk tidak ada: hasil 0 tidak bisa dipercaya"
        );
        let old = parse_updates("mgr=pacman\nage=400000\n");
        assert!(old.stale);
        let none = parse_updates("reboot=0\n");
        assert!(none.manager.is_empty() && !none.stale);
    }

    /// Jalankan potongan awk dnf dari skrip dengan contoh keluaran asli (baris terpotong, Obsoleting).
    #[test]
    #[cfg(unix)]
    fn dnf_awk_handles_wrapped_lines() {
        let script = UPDATES_SCRIPT;
        let start = script.find("DNFAWK='").unwrap() + 8;
        let end = start + script[start..].find("'\n").unwrap();
        let awk = &script[start..end];
        let sample = "\nkernel.x86_64                 5.14.0-503.15.1.el9_5        baseos\n\
python3-very-long-package-name-that-wraps.noarch\n                              1.2.3-4.el9                  appstream\n\
Security: kernel-core-5.14.0-427.el9.x86_64 is an installed security update\n\
Obsoleting Packages\ngrub2-tools.x86_64           1:2.06-80.el9                baseos\n";
        let out = std::process::Command::new("awk")
            .arg(awk)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut c| {
                use std::io::Write;
                c.stdin.take().unwrap().write_all(sample.as_bytes())?;
                c.wait_with_output()
            });
        let Ok(out) = out else { return }; // awk tidak tersedia
        let u = parse_updates(&format!(
            "mgr=dnf\nage=0\n{}",
            String::from_utf8_lossy(&out.stdout)
        ));
        assert_eq!(
            u.packages,
            vec![
                "kernel".to_string(),
                "python3-very-long-package-name-that-wraps".into()
            ]
        );
    }

    #[test]
    fn mount_with_spaces_and_missing_fields() {
        let s =
            parse("os=macOS 15.2\nkernel=Darwin 24.2.0\ndisk=/Volumes/Data Disk|100|40\ngarbage\n");
        assert_eq!(s.disks[0].mount, "/Volumes/Data Disk");
        assert_eq!(s.mem_total_bytes, 0);
        assert_eq!(s.uptime_secs, None);
    }
}
