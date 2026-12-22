//! Moniteur léger : CPU, processeur graphique, mémoire, réseau et disques.
//! Un thread mesure toutes les secondes et garde les 2 dernières minutes en mémoire.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

const HISTORY: usize = 120;
const DRIVE_FIXED: u32 = 3;

#[derive(Serialize, Clone, Default)]
pub struct Sample {
    /// Utilisation du processeur, 0 à 100
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    /// Octets par seconde
    pub net_down: u64,
    pub net_up: u64,
    /// Utilisation du processeur graphique, 0 à 100 (absent s'il n'y en a pas)
    pub gpu: Option<f32>,
    /// Mémoire vidéo dédiée utilisée (octets)
    pub gpu_mem: u64,
    /// Température de la carte graphique en °C (absente si le pilote ne la donne pas)
    pub gpu_temp: Option<f32>,
}

#[derive(Serialize, Clone)]
pub struct Disk {
    pub letter: String,
    pub used: u64,
    pub total: u64,
}

#[derive(Serialize, Clone)]
pub struct Gpu {
    pub name: String,
    /// Mémoire vidéo dédiée (octets)
    pub mem_total: u64,
    /// « luid_0x00000000_0x0000d3a5 », tel qu'il apparaît dans le nom des compteurs
    #[serde(skip)]
    luid: String,
    /// Le même identifiant sous sa forme d'origine (partie basse, partie haute)
    #[serde(skip)]
    luid_raw: (u32, i32),
}

#[derive(Serialize)]
pub struct MonitorState {
    pub gpu: Option<Gpu>,
    pub history: Vec<Sample>,
    pub disks: Vec<Disk>,
    pub top: TopProcs,
}

static HISTORY_BUF: OnceLock<Mutex<VecDeque<Sample>>> = OnceLock::new();

fn history() -> &'static Mutex<VecDeque<Sample>> {
    HISTORY_BUF.get_or_init(|| Mutex::new(VecDeque::with_capacity(HISTORY)))
}

fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// (inactif, total) en unités de 100 ns depuis le démarrage.
fn cpu_times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    // Le temps noyau inclut déjà le temps inactif.
    Some((ft(idle), ft(kernel) + ft(user)))
}

fn memory() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return (0, 0);
    }
    (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys)
}

/// Octets reçus et envoyés par les cartes réseau physiques actives.
fn net_octets() -> (u64, u64) {
    let (mut down, mut up) = (0u64, 0u64);
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for row in rows {
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            let hardware = flags & 0b001 != 0;
            let filter = flags & 0b010 != 0;
            // Les interfaces « filtre » (WFP, QoS…) dupliquent les compteurs de la vraie carte.
            if hardware && !filter && row.OperStatus == IfOperStatusUp {
                down += row.InOctets;
                up += row.OutOctets;
            }
        }
        FreeMibTable(table as *const _);
    }
    (down, up)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn disks() -> Vec<Disk> {
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = format!("{}:", (b'A' + i as u8) as char);
        let root = wide(&format!("{letter}\\"));
        unsafe {
            if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
                continue;
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)).is_ok() && total > 0 {
                out.push(Disk { letter, used: total - free, total });
            }
        }
    }
    out
}

pub fn state() -> MonitorState {
    MonitorState { gpu: gpu(), history: history().lock().unwrap().iter().cloned().collect(), disks: disks(), top: top() }
}

/// Démarre la mesure en continu. `on_sample` est appelé à chaque seconde,
/// avec les processus les plus gourmands. `detailed` : quelqu'un regarde la carte graphique et les
/// processus ; sinon, ces relevés, les plus coûteux, ne se font que toutes les 3 s.
pub fn start(detailed: impl Fn() -> bool + Send + 'static, on_sample: impl Fn(&Sample, &TopProcs) + Send + 'static) {
    std::thread::spawn(move || {
        let mut tracker = ProcTracker::new();
        let gpu_counters = gpu().and_then(|g| GpuCounters::open(&g));
        let mut last_cpu = cpu_times();
        let mut last_net = net_octets();
        let mut last_at = Instant::now();
        let mut detail_at = Instant::now();
        let mut g = GpuSample::default();
        let mut top = TopProcs::default();
        let mut turn = 0u32;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = Instant::now();
            let secs = now.duration_since(last_at).as_secs_f64().max(0.001);
            last_at = now;

            let cpu_now = cpu_times();
            let cpu = match (last_cpu, cpu_now) {
                (Some((i0, t0)), Some((i1, t1))) if t1 > t0 => {
                    (100.0 * (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64)).clamp(0.0, 100.0) as f32
                }
                _ => 0.0,
            };
            last_cpu = cpu_now;

            let net = net_octets();
            // saturating_sub : une carte qui disparaît fait baisser le total.
            let net_down = (net.0.saturating_sub(last_net.0) as f64 / secs) as u64;
            let net_up = (net.1.saturating_sub(last_net.1) as f64 / secs) as u64;
            last_net = net;

            let (mem_used, mem_total) = memory();
            let refresh = turn % 3 == 0 || detailed();
            turn = turn.wrapping_add(1);
            if refresh {
                g = gpu_counters.as_ref().map(|c| c.sample()).unwrap_or_default();
                top = tracker.sample(detail_at.elapsed().as_secs_f64().max(0.001), &g.by_pid);
                detail_at = Instant::now();
                *top_store().lock().unwrap() = top.clone();
            }
            let sample =
                Sample { cpu, mem_used, mem_total, net_down, net_up, gpu: g.usage, gpu_mem: g.mem, gpu_temp: g.temp };
            {
                let mut h = history().lock().unwrap();
                if h.len() == HISTORY {
                    h.pop_front();
                }
                h.push_back(sample.clone());
            }
            on_sample(&sample, &top);
        }
    });
}

/// 1536 → « 1,5 Ko »
pub fn fmt_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if i == 0 || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {}", s.replace('.', ","), UNITS[i])
}

/// Texte de l'infobulle de l'icône (limitée à 127 caractères par Windows).
pub fn tooltip(s: &Sample) -> String {
    let gpu = s.gpu.map(|g| format!(" · GPU {g:.0} %")).unwrap_or_default();
    format!(
        "Kiosky\nCPU {:.0} %{gpu}\nRAM {} / {}\n↓ {}/s  ↑ {}/s",
        s.cpu,
        fmt_bytes(s.mem_used),
        fmt_bytes(s.mem_total),
        fmt_bytes(s.net_down),
        fmt_bytes(s.net_up)
    )
}

// ───────────────────────────── Processeur graphique ─────────────────────────────

static GPU: OnceLock<Option<Gpu>> = OnceLock::new();

/// La carte graphique principale : celle qui a le plus de mémoire dédiée (sur un portable,
/// la carte dédiée plutôt que la puce intégrée).
pub fn gpu() -> Option<Gpu> {
    GPU.get_or_init(|| unsafe {
        const SOFTWARE: u32 = 2; // DXGI_ADAPTER_FLAG_SOFTWARE : rendu logiciel de Windows
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut best: Option<Gpu> = None;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            let mem_total = d.DedicatedVideoMemory as u64;
            if d.Flags & SOFTWARE != 0 || best.as_ref().is_some_and(|b| b.mem_total >= mem_total) {
                continue;
            }
            let len = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
            best = Some(Gpu {
                name: String::from_utf16_lossy(&d.Description[..len]).trim().to_string(),
                mem_total,
                luid: format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
                luid_raw: (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart),
            });
        }
        best
    })
    .clone()
}

const PDH_MORE_DATA: u32 = 0x800007D2;

// Température : la requête du Gestionnaire des tâches, adressée au pilote par le noyau graphique.
// Ces fonctions de gdi32 ne sont pas dans le crate `windows` : on les déclare.
#[repr(C)]
struct KmtOpenAdapter {
    luid_low: u32,
    luid_high: i32,
    handle: u32,
}

#[repr(C)]
struct KmtQueryAdapterInfo {
    handle: u32,
    kind: u32,
    data: *mut core::ffi::c_void,
    size: u32,
}

/// D3DKMT_ADAPTER_PERFDATA
#[repr(C)]
#[derive(Default)]
struct KmtPerfData {
    physical_adapter: u32,
    memory_frequency: u64,
    max_memory_frequency: u64,
    max_memory_frequency_oc: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    /// Dixièmes de pour cent
    power: u32,
    /// Dixièmes de degré Celsius
    temperature: u32,
    power_state_override: u8,
}

const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTOpenAdapterFromLuid(args: *mut KmtOpenAdapter) -> i32;
    fn D3DKMTQueryAdapterInfo(args: *mut KmtQueryAdapterInfo) -> i32;
}

/// Un relevé de la carte graphique.
#[derive(Default)]
struct GpuSample {
    /// 0 à 100
    usage: Option<f32>,
    /// Mémoire dédiée utilisée (octets)
    mem: u64,
    temp: Option<f32>,
    /// Utilisation par processus, 0 à 100
    by_pid: HashMap<u32, f32>,
}

/// Compteurs de performance de Windows, les mêmes que ceux du Gestionnaire des tâches :
/// ils fonctionnent avec toutes les marques de cartes.
struct GpuCounters {
    query: isize,
    engine: isize,
    memory: isize,
    luid: String,
    /// Carte ouverte auprès du noyau graphique (0 : refusé, pas de température)
    adapter: u32,
}

impl GpuCounters {
    fn open(gpu: &Gpu) -> Option<Self> {
        unsafe {
            let mut query = 0isize;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |path: &str| {
                let mut counter = 0isize;
                let path = wide(path);
                (PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) == 0).then_some(counter)
            };
            let Some(engine) = add(r"\GPU Engine(*)\Utilization Percentage") else {
                PdhCloseQuery(query);
                return None;
            };
            let memory = add(r"\GPU Adapter Memory(*)\Dedicated Usage").unwrap_or(0);
            // Un pourcentage se calcule entre deux relevés : celui-ci sert de point de départ.
            PdhCollectQueryData(query);
            let mut kmt = KmtOpenAdapter { luid_low: gpu.luid_raw.0, luid_high: gpu.luid_raw.1, handle: 0 };
            let adapter = if D3DKMTOpenAdapterFromLuid(&mut kmt) == 0 { kmt.handle } else { 0 };
            Some(Self { query, engine, memory, luid: gpu.luid.clone(), adapter })
        }
    }

    /// Valeur de chaque instance du compteur (nom en minuscules).
    fn values(counter: isize) -> Vec<(String, f64)> {
        if counter == 0 {
            return Vec::new();
        }
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA {
                return Vec::new();
            }
            // Tampon de u64 pour l'alignement : les éléments sont suivis de leurs noms.
            let mut buf: Vec<u64> = vec![0; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return Vec::new(); // une instance est apparue entre les deux appels : au prochain relevé
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                // 0 et 1 : donnée valide ; une instance toute neuve n'a pas encore de valeur.
                .filter(|it| it.FmtValue.CStatus <= 1 && !it.szName.is_null())
                .map(|it| (it.szName.to_string().unwrap_or_default().to_lowercase(), it.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }

    fn temperature(&self) -> Option<f32> {
        if self.adapter == 0 {
            return None;
        }
        let mut data = KmtPerfData::default();
        let mut query = KmtQueryAdapterInfo {
            handle: self.adapter,
            kind: KMTQAITYPE_ADAPTERPERFDATA,
            data: (&mut data as *mut KmtPerfData).cast(),
            size: std::mem::size_of::<KmtPerfData>() as u32,
        };
        // 0 : le pilote ne donne pas la température (puces intégrées, machines virtuelles).
        (unsafe { D3DKMTQueryAdapterInfo(&mut query) } == 0 && data.temperature > 0)
            .then(|| data.temperature as f32 / 10.0)
    }

    fn sample(&self) -> GpuSample {
        unsafe { PdhCollectQueryData(self.query) };
        // Une instance par processus et par moteur (« pid_1234_luid_…_phys_0_eng_0_engtype_3d »).
        // Carte : on additionne les processus de chaque moteur, puis on garde le moteur le plus chargé.
        // Processus : son moteur le plus chargé. C'est le calcul du Gestionnaire des tâches.
        let mut engines: HashMap<String, f64> = HashMap::new();
        let mut by_pid: HashMap<u32, f32> = HashMap::new();
        for (name, value) in Self::values(self.engine) {
            let Some(at) = name.find(&self.luid) else { continue };
            *engines.entry(name[at..].to_string()).or_default() += value;
            let pid = name.strip_prefix("pid_").and_then(|n| n.split('_').next()).and_then(|p| p.parse().ok());
            if let Some(pid) = pid {
                let v = by_pid.entry(pid).or_default();
                *v = v.max(value as f32);
            }
        }
        let usage = engines.values().fold(0.0f64, |a, &b| a.max(b)).clamp(0.0, 100.0);
        let mem: f64 = Self::values(self.memory).iter().filter(|(n, _)| n.contains(&self.luid)).map(|(_, v)| v).sum();
        GpuSample { usage: Some(usage as f32), mem: mem.max(0.0) as u64, temp: self.temperature(), by_pid }
    }
}

// ───────────────────────────── Processus ─────────────────────────────

/// Processus regroupés par exécutable (les 20 processus de Chrome = une ligne).
#[derive(Serialize, Clone)]
pub struct ProcGroup {
    pub name: String,
    pub pids: Vec<u32>,
    /// Part du processeur, 0 à 100 (tous cœurs confondus, comme le Gestionnaire des tâches)
    pub cpu: f32,
    /// Mémoire privée (octets), la valeur affichée par défaut dans le Gestionnaire des tâches
    pub mem: u64,
    /// Part du processeur graphique, 0 à 100
    pub gpu: f32,
    pub system: bool,
}

#[derive(Serialize, Clone, Default)]
pub struct TopProcs {
    pub cpu: Vec<ProcGroup>,
    pub mem: Vec<ProcGroup>,
    /// Vide sans carte graphique, ou quand aucun processus ne s'en sert
    pub gpu: Vec<ProcGroup>,
}

/// Début de SYSTEM_PROCESS_INFORMATION (x64). La structure du crate `windows`
/// cache les temps CPU dans des champs « Reserved » : on la redéclare.
#[repr(C)]
struct SpiHead {
    next: u32,
    threads: u32,
    private_ws: i64,
    hard_faults: u32,
    threads_hw: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    name_len: u16,
    name_max: u16,
    name_buf: *const u16,
    base_priority: i32,
    pid: usize,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, info: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;

struct ProcRaw {
    pid: u32,
    name: String,
    /// Temps CPU cumulé (100 ns) et date de création, pour repérer un PID réutilisé
    cpu_time: u64,
    create_time: i64,
    mem: u64,
}

/// Tous les processus en un seul appel système (bien moins coûteux qu'ouvrir chaque processus).
fn processes() -> Vec<ProcRaw> {
    let mut buf: Vec<u64> = vec![0; 128 * 1024];
    let mut ok = false;
    for _ in 0..5 {
        let mut ret = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut ret)
        };
        if status == 0 {
            ok = true;
            break;
        }
        // STATUS_INFO_LENGTH_MISMATCH : tampon trop petit, on agrandit.
        buf = vec![0; (ret as usize / 8).max(buf.len() * 2) + 4096];
    }
    if !ok {
        return Vec::new();
    }
    let mut out = Vec::new();
    let base = buf.as_ptr() as *const u8;
    let mut offset = 0usize;
    unsafe {
        loop {
            let p = &*(base.add(offset) as *const SpiHead);
            let name = if p.name_buf.is_null() || p.name_len == 0 {
                if p.pid == 0 { "Processus inactif du système".into() } else { "System".into() }
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(p.name_buf, p.name_len as usize / 2))
            };
            out.push(ProcRaw {
                pid: p.pid as u32,
                name,
                cpu_time: (p.user_time + p.kernel_time).max(0) as u64,
                create_time: p.create_time,
                mem: p.private_ws.max(0) as u64,
            });
            if p.next == 0 {
                break;
            }
            offset += p.next as usize;
        }
    }
    out
}

static TOP: OnceLock<Mutex<TopProcs>> = OnceLock::new();

fn top_store() -> &'static Mutex<TopProcs> {
    TOP.get_or_init(|| Mutex::new(TopProcs::default()))
}

pub fn top() -> TopProcs {
    top_store().lock().unwrap().clone()
}

/// Mesure l'activité des processus entre deux appels.
struct ProcTracker {
    last: HashMap<u32, (u64, i64)>,
    /// Processus Windows ou non, déterminé une fois par processus (lire le chemin coûte cher)
    system: HashMap<(u32, i64), bool>,
    cpus: f64,
}

impl ProcTracker {
    fn new() -> Self {
        let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let mut t = Self { last: HashMap::new(), system: HashMap::new(), cpus };
        t.sample(1.0, &HashMap::new());
        t
    }

    fn sample(&mut self, secs: f64, gpu: &HashMap<u32, f32>) -> TopProcs {
        let procs = processes();
        let mut groups: HashMap<String, ProcGroup> = HashMap::new();
        let mut next = HashMap::with_capacity(procs.len());
        let window = secs * 1e7 * self.cpus; // temps CPU disponible, en 100 ns
        for p in procs {
            if p.pid == 0 {
                continue; // « inactif » = le complément de l'utilisation
            }
            let cpu = match self.last.get(&p.pid) {
                Some(&(t0, created)) if created == p.create_time && p.cpu_time >= t0 => {
                    ((p.cpu_time - t0) as f64 / window * 100.0) as f32
                }
                _ => 0.0,
            };
            next.insert(p.pid, (p.cpu_time, p.create_time));
            let system = *self.system.entry((p.pid, p.create_time)).or_insert_with(|| {
                let path = crate::audio::process_path(p.pid).unwrap_or_default();
                crate::ports::is_system(p.pid, &p.name, &path)
            });
            let g = groups.entry(p.name.to_lowercase()).or_insert_with(|| ProcGroup {
                name: p.name.clone(),
                pids: Vec::new(),
                cpu: 0.0,
                mem: 0,
                gpu: 0.0,
                system,
            });
            g.pids.push(p.pid);
            g.cpu += cpu;
            g.mem += p.mem;
            g.gpu += gpu.get(&p.pid).copied().unwrap_or(0.0);
            g.system &= system;
        }
        self.system.retain(|k, _| next.contains_key(&k.0));
        self.last = next;

        let mut all: Vec<ProcGroup> = groups.into_values().collect();
        for g in &mut all {
            g.cpu = g.cpu.min(100.0);
            g.gpu = g.gpu.min(100.0);
        }
        all.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        let cpu = all.iter().take(5).cloned().collect();
        all.sort_by(|a, b| b.mem.cmp(&a.mem));
        let mem = all.iter().take(5).cloned().collect();
        all.sort_by(|a, b| b.gpu.total_cmp(&a.gpu));
        // Sous 0,5 %, la ligne afficherait « 0 % ».
        let gpu = all.iter().take(5).filter(|g| g.gpu >= 0.5).cloned().collect();
        TopProcs { cpu, mem, gpu }
    }
}

// ───────────────────────────── Icône dynamique ─────────────────────────────

/// Icône 32×32 de la zone de notification : une jauge verticale remplie selon le CPU.
pub fn gauge_icon(cpu: f32) -> Vec<u8> {
    const S: usize = 32;
    let mut px = vec![0u8; S * S * 4];
    let fill = if cpu >= 90.0 {
        [0xE8, 0x48, 0x3C, 0xFF]
    } else if cpu >= 70.0 {
        [0xF5, 0xA6, 0x23, 0xFF]
    } else {
        [0x3A, 0x9B, 0xF0, 0xFF]
    };
    // Cadre blanc de x 6..26, y 2..30 ; la jauge se remplit de bas en haut à l'intérieur.
    let (x0, x1, y0, y1) = (6usize, 26usize, 2usize, 30usize);
    let (inner_top, inner_bottom) = (y0 + 3, y1 - 3);
    let fill_h = ((cpu.clamp(0.0, 100.0) / 100.0) * (inner_bottom - inner_top) as f32).round() as usize;
    // Au moins une ligne : on voit que l'icône est vivante même à 0 %.
    let fill_top = inner_bottom - fill_h.max(1);
    for y in y0..y1 {
        for x in x0..x1 {
            let corner = (x == x0 || x == x1 - 1) && (y == y0 || y == y1 - 1);
            if corner {
                continue; // coins arrondis
            }
            let border = x < x0 + 2 || x >= x1 - 2 || y < y0 + 2 || y >= y1 - 2;
            let color = if border {
                [0xFF, 0xFF, 0xFF, 0xFF]
            } else if y >= fill_top && y < inner_bottom && x > x0 + 2 && x < x1 - 3 {
                fill
            } else {
                [0x20, 0x20, 0x20, 0xC0]
            };
            let i = (y * S + x) * 4;
            px[i..i + 4].copy_from_slice(&color);
        }
    }
    px
}
