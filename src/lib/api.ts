import { invoke } from "@tauri-apps/api/core";

export type ConvResult = { title: string; value: string; copy: string; hint: string; error: boolean; action: string };

export type Snippet = { trigger: string; text: string };
export type PresetRule = { key: string; volume: number; muted: boolean };
export type VolumePreset = { name: string; rules: PresetRule[] };
export type Settings = {
  palette_shortcut: string;
  mic_shortcut: string;
  expander_enabled: boolean;
  snippets: Snippet[];
  presets: VolumePreset[];
  picker_shortcut: string;
  color_format: ColorFormat;
  colors: string[];
  monitor_tooltip: boolean;
  monitor_tray_icon: boolean;
  cleaned_total: number;
  ports_hide_system: boolean;
  clean_folder_names: string[];
  clean_roots: string[];
  folder_shortcuts: FolderShortcut[];
  disabled_modules: string[];
  palette_disabled: string[];
  widget_enabled: boolean;
  widget_items: string[];
  widget_order: string[];
  widget_mode: "free" | "taskbar-left" | "taskbar-right";
  widget_pos: [number, number] | null;
  widget_vertical: boolean;
  widget_opacity: number;
  dock_enabled: boolean;
  dock_full: boolean;
  dock_hide: boolean;
  dock_replace: boolean;
  dock_winkey: boolean;
  dock_all_screens: boolean;
  dock_tray: boolean;
  dock_pins: { id: string; name: string }[];
  dock_items: string[];
  update_check: boolean;
  updates_ignored: string[];
  ai_provider: "claude" | "gemini";
  ai_claude_model: string;
  ai_gemini_model: string;
  project_roots: string[];
  project_favorites: string[];
  project_opened: Record<string, number>;
  ssh_tunnels: SshTunnel[];
  ssh_projects: SshProject[];
};
export type DockWindow = { hwnd: number; title: string; active: boolean; minimized: boolean };
export type Control = { wifi: boolean | null; wifi_name: string; bluetooth: boolean | null; brightness: number | null };
/** Minuteur : `ends` en ms Unix (0 : aucun), `total` en secondes */
export type Timer = { ends: number; total: number; done: boolean };
/** Icône de notification d'une application */
export type TrayIcon = { id: number; tip: string; image: string };
/** Fenêtre à montrer en aperçu ; `width` à 0 : pas d'image (réduite) */
export type PreviewWindow = { hwnd: number; title: string; width: number; height: number };
export type StartApp = { name: string; action: string };
export type DockApp = { id: string; name: string; pinned: boolean; windows: DockWindow[] };
/** Ligne d'un menu de la barre des tâches : une action, un séparateur (`sep`) ou un simple texte. */
export type DockMenuItem = {
  label?: string;
  hint?: string;
  icon?: string;
  action?: string;
  /** Action du bouton de fermeture, à droite */
  close?: string;
  active?: boolean;
  dim?: boolean;
  danger?: boolean;
  sep?: boolean;
};
export type Project = {
  name: string;
  path: string;
  tags: string[];
  git: boolean;
  branch: string | null;
  modified: number;
  editor: string;
};
export type GitStatus = { path: string; branch: string | null; changes: number; ahead: number; behind: number };
export type EnvVar = { name: string; value: string; expand: boolean };
export type EnvState = { user: EnvVar[]; machine: EnvVar[]; is_admin: boolean; undo: string | null };
export type PathCheck = { entry: string; expanded: string; exists: boolean };
export type ShellOutput = { output: string; code: number; ms: number; timed_out: boolean };
export type Distro = { name: string; running: boolean; version: number; default: boolean };
export type WslState = { installed: boolean; distros: Distro[] };
export type Container = {
  id: string;
  name: string;
  image: string;
  running: boolean;
  status: string;
  ports: number[];
  project: string | null;
};
export type DockerState = {
  installed: boolean;
  running: boolean;
  containers: Container[];
  desktop_path: string | null;
  error: string | null;
};
export type ScanProgress = { dirs: number; found: number };
export type FolderShortcut = { name: string; path: string; shortcut: string; open_with: string };
export type KnownFolder = { name: string; path: string };
export type Opener = { id: string; name: string; kind: "explorer" | "terminal" | "editor" };
export type ColorFormat = "hex" | "rgb" | "hsl";

export type PickerFrame = { grid: number; pixels: number[]; x: number; y: number };

export type CleanCategory = {
  id: string;
  name: string;
  description: string;
  size: number;
  files: number;
  needs_admin: boolean;
  available: boolean;
  recommended: boolean;
};
export type CleanScan = { categories: CleanCategory[]; is_admin: boolean };
export type CleanReport = { freed: number; deleted: number; skipped: number; kept: string[] };
export type SearchProgress = { phase: "search" | "measure"; dirs: number; found: number; measured: number };

export type PortEntry = {
  proto: "TCP" | "UDP";
  local_addr: string;
  local_port: number;
  remote_addr: string;
  remote_port: number;
  state: string;
  listening: boolean;
  pid: number;
  process: string;
  path: string;
  system: boolean;
};

export type Adapter = {
  name: string;
  description: string;
  kind: "wifi" | "ethernet" | "vpn" | "virtual" | "other";
  ipv4: string[];
  prefix: number;
  ipv6: string[];
  gateway: string[];
  dns: string[];
  mac: string;
  speed: number;
  dhcp: boolean;
};
export type PublicIp = { ipv4: string | null; ipv6: string | null; country: string };
export type DnsAnswer = { host: string; addresses: string[]; ms: number };
export type SpeedProgress = { phase: "ping" | "down" | "up"; mbps: number; progress: number };
export type SpeedResult = { ping_ms: number; jitter_ms: number; down_mbps: number; up_mbps: number };
export type HostLine = { raw: string; entry: boolean; ip: string; names: string; comment: string; enabled: boolean };
export type HostsState = { lines: HostLine[]; stamp: string; is_admin: boolean; undo: boolean; path: string };

export type Locker = {
  pid: number;
  name: string;
  app: string;
  kind: "app" | "service" | "explorer" | "console" | "critical";
  path: string;
  system: boolean;
  files: string[];
};
export type LockReport = { path: string; is_dir: boolean; files: number; truncated: boolean; lockers: Locker[] };
export type DevTool = {
  id: string;
  name: string;
  group: string;
  installed: boolean;
  version: string;
  path: string;
  others: string[];
  winget: string[];
};
export type DevToolUpdate = { id: string; available: string; command: string };
export type SshProject = { name: string; host: string; path: string };
export type SshTunnel = { host: string; local_port: number; remote_host: string; remote_port: number };
export type SshLine = { raw: string; key: string; value: string };
export type SshBlock = { before: string[]; header: string; kind: "host" | "match" | "global"; patterns: string; lines: SshLine[] };
export type SshKey = { name: string; path: string; kind: string; comment: string; public: string | null; has_private: boolean };
export type SshState = { blocks: SshBlock[]; stamp: string; undo: boolean; dir: string; keys: SshKey[]; vscode: boolean };

export type FoundFolder = {
  path: string;
  name: string;
  parent: string;
  size: number;
  files: number;
  modified: number;
};

export type Sample = {
  cpu: number;
  mem_used: number;
  mem_total: number;
  net_down: number;
  net_up: number;
  gpu: number | null;
  gpu_mem: number;
  gpu_temp: number | null;
};
export type Gpu = { name: string; mem_total: number };
export type Disk = { letter: string; used: number; total: number };
export type ProcGroup = { name: string; pids: number[]; cpu: number; mem: number; gpu: number; system: boolean };
export type TopProcs = { cpu: ProcGroup[]; mem: ProcGroup[]; gpu: ProcGroup[] };
export type MonitorState = { gpu: Gpu | null; history: Sample[]; disks: Disk[]; top: TopProcs };
export type UpdateInfo = { version: string; notes: string };
export type ChatMessage = { role: "user" | "assistant"; content: string };
export type AppUpdate = { name: string; id: string; version: string; available: string };
export type UpdatesState = { installed: boolean; apps: AppUpdate[]; checked_at: number; error: string | null };

export type AudioApp = {
  key: string;
  name: string;
  pids: number[];
  volume: number;
  muted: boolean;
  active: boolean;
  output: string | null;
};
export type AudioDevice = { id: string; name: string; default: boolean };
export type Mic = { name: string; muted: boolean; volume: number };
export type AudioLevels = { master: number; mic: number; apps: [string, number][] };
export type MixerState = { master: number; master_muted: boolean; apps: AudioApp[] };

export type StartupItem = {
  id: string;
  name: string;
  command: string;
  source: string;
  kind: "registry" | "folder" | "task";
  enabled: boolean;
  needs_admin: boolean;
  impact_ms: number | null;
  exe: string;
};
export type BootEntry = { date: string; total_ms: number; main_ms: number; post_ms: number };
export type StartupReport = {
  items: StartupItem[];
  is_admin: boolean;
  boot_history: BootEntry[];
  perf_available: boolean;
  tasks_error: string | null;
};

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  settingsWarning: () => invoke<string | null>("get_settings_warning"),
  dismissSettingsWarning: () => invoke<void>("dismiss_settings_warning"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),

  convert: (input: string) => invoke<ConvResult[]>("convert", { input }),
  hidePalette: () => invoke<void>("hide_palette"),

  getMixer: () => invoke<MixerState>("get_mixer"),
  setMasterVolume: (volume: number) => invoke<void>("set_master_volume", { volume }),
  setMasterMute: (muted: boolean) => invoke<void>("set_master_mute", { muted }),
  setAppVolume: (key: string, volume: number) => invoke<void>("set_app_volume", { key, volume }),
  setAppMute: (key: string, muted: boolean) => invoke<void>("set_app_mute", { key, muted }),
  applyPreset: (name: string) => invoke<void>("apply_preset", { name }),
  getAudioDevices: () => invoke<{ outputs: AudioDevice[]; inputs: AudioDevice[] }>("get_audio_devices"),
  setAppOutput: (key: string, device: string) => invoke<void>("set_app_output", { key, device }),
  getMic: () => invoke<Mic>("get_mic"),
  setMicMute: (muted: boolean) => invoke<void>("set_mic_mute", { muted }),
  setMicVolume: (volume: number) => invoke<void>("set_mic_volume", { volume }),
  startMeters: () => invoke<void>("start_meters"),
  stopMeters: () => invoke<void>("stop_meters"),

  getStartup: () => invoke<StartupReport>("get_startup"),
  setStartupEnabled: (id: string, enabled: boolean) =>
    invoke<void>("set_startup_enabled", { id, enabled }),
  restartAsAdmin: () => invoke<void>("restart_as_admin"),

  pickColor: () => invoke<void>("pick_color"),

  scanCleanup: () => invoke<CleanScan>("scan_cleanup"),
  runCleanup: (ids: string[]) => invoke<CleanReport>("run_cleanup", { ids }),
  findFolders: () => invoke<FoundFolder[]>("find_folders"),
  deleteFolders: (paths: string[]) => invoke<CleanReport>("delete_folders", { paths }),
  pickFolder: () => invoke<string | null>("pick_folder"),

  getPorts: () => invoke<PortEntry[]>("get_ports"),
  killProcess: (pid: number) => invoke<void>("kill_process", { pid }),

  getNetwork: () => invoke<Adapter[]>("get_network"),
  getPublicIp: () => invoke<PublicIp>("get_public_ip"),
  dnsLookup: (host: string) => invoke<DnsAnswer>("dns_lookup", { host }),
  flushDns: () => invoke<void>("flush_dns"),
  runSpeedtest: () => invoke<SpeedResult | null>("run_speedtest"),
  stopSpeedtest: () => invoke<void>("stop_speedtest"),
  getHosts: () => invoke<HostsState>("get_hosts"),
  saveHosts: (lines: HostLine[], stamp: string) => invoke<void>("save_hosts", { lines, stamp }),
  undoHosts: () => invoke<void>("undo_hosts"),

  getSsh: () => invoke<SshState>("get_ssh"),
  saveSsh: (blocks: SshBlock[], stamp: string) => invoke<void>("save_ssh", { blocks, stamp }),
  undoSsh: () => invoke<void>("undo_ssh"),
  sshConnect: (alias: string, vscode = false) => invoke<void>("ssh_connect", { alias, vscode }),
  sshOpenProject: (p: SshProject, vscode = false) => invoke<void>("ssh_open_project", { host: p.host, path: p.path, vscode }),

  sshKeygen: (name: string, comment: string, passphrase: boolean) => invoke<void>("ssh_keygen", { name, comment, passphrase }),
  sshSendKey: (key: string, alias: string) => invoke<void>("ssh_send_key", { key, alias }),
  sshForget: (alias: string) => invoke<string>("ssh_forget", { alias }),
  sshTunnelStart: (tunnel: SshTunnel) => invoke<void>("ssh_tunnel_start", { tunnel }),
  sshTunnelStop: (id: string) => invoke<void>("ssh_tunnel_stop", { id }),
  sshTunnelsRunning: () => invoke<string[]>("ssh_tunnels_running"),

  pickLockTarget: (folder: boolean) => invoke<string | null>("pick_lock_target", { folder }),
  checkLocks: (path: string) => invoke<LockReport>("check_locks", { path }),
  getDevtools: () => invoke<DevTool[]>("get_devtools"),
  getDevtoolUpdates: () => invoke<DevToolUpdate[]>("get_devtool_updates"),

  getMonitor: () => invoke<MonitorState>("get_monitor"),
  killProcesses: (pids: number[]) => invoke<void>("kill_processes", { pids }),
  getOpeners: () => invoke<Opener[]>("get_openers"),
  getKnownFolders: () => invoke<KnownFolder[]>("get_known_folders"),
  getProjects: () => invoke<Project[]>("get_projects"),
  scanProjects: () => invoke<Project[]>("scan_projects"),
  gitStatus: (paths: string[]) => invoke<GitStatus[]>("git_status", { paths }),
  openProject: (path: string, opener: string) => invoke<void>("open_project", { path, opener }),
  getEnv: () => invoke<EnvState>("get_env"),
  setEnv: (machine: boolean, name: string, value: string) => invoke<void>("set_env", { machine, name, value }),
  deleteEnv: (machine: boolean, name: string) => invoke<void>("delete_env", { machine, name }),
  undoEnv: () => invoke<string>("undo_env"),
  checkPaths: (entries: string[]) => invoke<PathCheck[]>("check_paths", { entries }),
  openWith: (id: string, path: string) => invoke<void>("open_with", { id, path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  runAction: (action: string) => invoke<void>("run_action", { action }),
  paletteHome: () => invoke<ConvResult[]>("palette_home"),
  getWsl: () => invoke<WslState>("get_wsl"),
  wslAction: (name: string, action: string) => invoke<void>("wsl_action", { name, action }),
  getDocker: () => invoke<DockerState>("get_docker"),
  dockerAction: (ids: string[], action: string) => invoke<void>("docker_action", { ids, action }),
  dockerLogs: (id: string) => invoke<string>("docker_logs", { id }),
  startDockerDesktop: () => invoke<void>("start_docker_desktop"),
  fitWidget: (width: number, height: number) => invoke<void>("fit_widget", { width, height }),
  taskbarHeight: () => invoke<number | null>("taskbar_height"),
  getMedia: () =>
    invoke<{ title: string; artist: string; app: string; playing: boolean; cover: string | null } | null>("get_media"),
  mediaFocus: () => invoke<void>("media_focus"),
  showTip: (text: string, anchorX: number, anchorW: number) => invoke<number>("show_tip", { text, anchorX, anchorW }),
  placeTip: (width: number, height: number, seq: number) => invoke<void>("place_tip", { width, height, seq }),
  hideTip: () => invoke<void>("hide_tip"),
  getDockApps: () => invoke<DockApp[]>("get_dock_apps"),
  fitDock: (width: number, height: number) => invoke<void>("fit_dock", { width, height }),
  openDockMenu: (key: string, center: number, items: { title: string; items: DockMenuItem[] }) =>
    invoke<void>("open_dock_menu", { key, center, items }),
  placeDockMenu: (width: number, height: number) => invoke<void>("place_dock_menu", { width, height }),
  closeDockMenu: () => invoke<void>("close_dock_menu"),
  dockAction: (action: string) => invoke<void>("dock_action", { action }),
  getStartApps: () => invoke<StartApp[]>("get_start_apps"),
  hideStartMenu: () => invoke<void>("hide_start_menu"),
  getDockTray: () => invoke<TrayIcon[]>("get_dock_tray"),
  dockTrayClick: (id: number, button: string) => invoke<void>("dock_tray_click", { id, button }),
  showPreview: (id: string, center: number) => invoke<void>("show_preview", { id, center }),
  placePreview: (id: string, width: number, height: number, slots: { hwnd: number; x: number; y: number; width: number; height: number }[]) =>
    invoke<void>("place_preview", { id, width, height, slots }),
  hidePreview: () => invoke<void>("hide_preview"),
  getControl: () => invoke<Control>("get_control"),
  setRadio: (kind: "wifi" | "bluetooth", on: boolean) => invoke<void>("set_radio", { kind, on }),
  setBrightness: (level: number) => invoke<void>("set_brightness", { level }),
  getTimer: () => invoke<Timer>("get_timer"),
  setTimer: (seconds: number) => invoke<void>("set_timer", { seconds }),
  fitControl: (height: number) => invoke<void>("fit_control", { height }),
  hideControl: () => invoke<void>("hide_control"),
  importDockPins: () => invoke<number>("import_dock_pins"),
  mediaControl: (action: "toggle" | "next" | "prev") => invoke<void>("media_control", { action }),
  getVolume: () => invoke<{ volume: number; muted: boolean }>("get_volume"),
  getBattery: () => invoke<{ present: boolean; percent: number; charging: boolean }>("get_battery"),
  runShell: (cmd: string) => invoke<ShellOutput>("run_shell", { cmd }),
  getIcons: (actions: string[]) => invoke<Record<string, string>>("get_icons", { actions }),

  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<void>("set_autostart", { enabled }),

  aiChat: (id: number, messages: ChatMessage[]) => invoke<void>("ai_chat", { id, messages }),
  aiStop: () => invoke<void>("ai_stop"),
  aiKeyStatus: () => invoke<{ claude: boolean; gemini: boolean }>("ai_key_status"),
  aiSetKey: (provider: string, key: string) => invoke<void>("ai_set_key", { provider, key }),
  aiGeminiModels: () => invoke<string[]>("ai_gemini_models"),
  getClipboardText: () => invoke<string | null>("get_clipboard_text"),

  getAppUpdates: (refresh: boolean) => invoke<UpdatesState>("get_app_updates", { refresh }),
  upgradeApp: (id: string, reinstall = false) => invoke<void>("upgrade_app", { id, reinstall }),

  checkUpdate: () => invoke<UpdateInfo | null>("check_update"),
  pendingUpdate: () => invoke<UpdateInfo | null>("pending_update"),
  installUpdate: () => invoke<void>("install_update"),
};

/** Copie dans le presse-papiers, avec repli si l'API moderne est refusée. */
export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
  }
}

export const fmtSeconds = (ms: number) =>
  (ms / 1000).toLocaleString("fr-FR", { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " s";

/** 1536 → « 1,5 Ko » */
export function fmtBytes(b: number): string {
  const units = ["o", "Ko", "Mo", "Go", "To"];
  let v = b;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const digits = i === 0 || v >= 100 ? 0 : 1;
  return v.toLocaleString("fr-FR", { maximumFractionDigits: digits }) + " " + units[i];
}

/** « #0067C0 » → texte dans le format voulu (même calcul que colorpicker.rs) */
export function formatColor(hex: string, format: ColorFormat): string {
  const n = parseInt(hex.slice(1), 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  if (format === "rgb") return `rgb(${r}, ${g}, ${b})`;
  if (format === "hsl") {
    const [rf, gf, bf] = [r / 255, g / 255, b / 255];
    const max = Math.max(rf, gf, bf);
    const min = Math.min(rf, gf, bf);
    const l = (max + min) / 2;
    const d = max - min;
    let h = 0;
    let s = 0;
    if (d !== 0) {
      s = d / (1 - Math.abs(2 * l - 1));
      h = max === rf ? ((gf - bf) / d + 6) % 6 : max === gf ? (bf - rf) / d + 2 : (rf - gf) / d + 4;
      h *= 60;
    }
    return `hsl(${Math.round(h)}, ${Math.round(s * 100)}%, ${Math.round(l * 100)}%)`;
  }
  return hex.toUpperCase();
}

/** Couleur de texte lisible sur un fond donné */
export function contrastOn(hex: string): string {
  const n = parseInt(hex.slice(1), 16);
  const lum = (0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255;
  return lum > 0.6 ? "#000" : "#fff";
}
