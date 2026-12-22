<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Icon from "./lib/Icon.svelte";
  import { api, fmtBytes, type DockApp, type DockerState, type DockMenuItem, type Sample, type Settings, type Timer, type TopProcs, type TrayIcon } from "./lib/api";
  import { DOCK_ITEMS } from "./lib/dock";

  // Barre des tâches de Kiosky. Rust suit les fenêtres et place la barre (dock.rs) ; ici, l'affichage
  // et le contenu des menus, montrés dans une fenêtre à part (DockMenu.svelte).

  let settings = $state<Settings | null>(null);
  let apps = $state<DockApp[]>([]);
  let icons = $state<Record<string, string>>({});
  let now = $state(new Date());
  let sample = $state<Sample | null>(null);
  let top = $state<TopProcs | null>(null);
  let ports = $state<{ port: number; process: string }[]>([]);
  let tunnels = $state<string[]>([]);
  let docker = $state<DockerState | null>(null);
  let battery = $state<{ present: boolean; percent: number; charging: boolean } | null>(null);

  let tray = $state<TrayIcon[]>([]);
  let timer = $state<Timer>({ ends: 0, total: 0, done: false });

  let startEl: HTMLDivElement;
  let appsEl: HTMLDivElement;
  let modsEl: HTMLDivElement;

  const items = $derived(
    (settings?.dock_items ?? []).filter((id) => {
      const item = DOCK_ITEMS.find((d) => d.id === id);
      return item && !(item.module && settings!.disabled_modules.includes(item.module));
    }),
  );
  const full = $derived(!!settings?.dock_full);
  const replace = $derived(!!settings?.dock_replace);
  /** Barre de l'écran principal : la seule où celle de Windows peut revenir. */
  const main = getCurrentWindow().label === "dock";
  const running = $derived(docker?.containers.filter((c) => c.running) ?? []);

  // ─── Données ───

  async function load() {
    settings = await api.getSettings();
    refresh();
    refreshDocker();
  }

  async function refresh() {
    if (items.includes("ports")) {
      const list = await api.getPorts().catch(() => []);
      const seen = new Map<number, string>();
      for (const p of list) if (p.proto === "TCP" && p.listening && !p.system && !seen.has(p.local_port)) seen.set(p.local_port, p.process);
      ports = [...seen].sort((a, b) => a[0] - b[0]).map(([port, process]) => ({ port, process }));
    }
    if (items.includes("battery")) battery = await api.getBattery().catch(() => null);
    if (items.includes("ssh")) tunnels = await api.sshTunnelsRunning().catch(() => []);
  }

  async function refreshDocker() {
    if (items.includes("docker")) docker = await api.getDocker().catch(() => null);
  }

  async function setApps(list: DockApp[]) {
    // Fenêtre ouverte, fermée ou réduite pendant l'aperçu : il se met à jour, ou se ferme avec la dernière.
    const before = apps.find((a) => a.id === previewed);
    const after = list.find((a) => a.id === previewed);
    const state = (a?: DockApp) => a?.windows.map((w) => `${w.hwnd}${w.minimized}`).join();
    apps = list;
    if (previewed && state(before) !== state(after)) api.showPreview(previewed, previewX);
    const missing = list.map((a) => a.id).filter((id) => !(id in icons));
    if (missing.length) icons = { ...icons, ...(await api.getIcons(missing).catch(() => ({}))) };
  }

  onMount(() => {
    load();
    api.getDockApps().then(setApps);
    if (main) api.getDockTray().then((t) => (tray = t));
    api.getTimer().then((t) => (timer = t));
    const timers = [setInterval(() => (now = new Date()), 1000), setInterval(refresh, 5000), setInterval(refreshDocker, 30000)];
    const uns = [
      listen<DockApp[]>("dock-apps", (e) => setApps(e.payload)),
      listen<Timer>("timer", (e) => (timer = e.payload)),
      listen<TrayIcon[]>("dock-tray", (e) => main && (tray = e.payload)),
      listen("dock-config", load),
      listen("settings-changed", load),
      listen<Sample>("monitor-sample", (e) => (sample = e.payload)),
      listen<TopProcs>("monitor-top", (e) => (top = e.payload)),
    ];
    return () => {
      timers.forEach(clearInterval);
      uns.forEach((u) => u.then((f) => f()));
    };
  });

  // ─── Taille : la largeur naturelle du contenu, même si la fenêtre est encore trop étroite ───

  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

  /** Une application arrive ou part : son bouton s'ouvre ou se ferme en largeur. */
  const grow = (_: Element) => ({
    duration: still || !settings ? 0 : 160,
    css: (t: number) => `width:${44 * t}px;margin-right:${2 * t - 2}px;opacity:${t};overflow:hidden`,
  });

  let lastSize = "";
  $effect(() => {
    void [apps, items, ports, tunnels, docker, sample, full, replace, battery?.present, tray.length, timer.ends, timer.done];
    tick().then(() => {
      if (!settings) return;
      // Calculée, pas mesurée : une application qui arrive ou part s'élargit ou se réduit peu à peu.
      const width = startEl.offsetWidth + Math.max(0, apps.length * 46 - 2) + modsEl.offsetWidth + 14;
      const height = full ? 48 : 56;
      const key = `${width}x${height}`;
      if (key !== lastSize) api.fitDock(width, height);
      lastSize = key;
    });
  });

  // ─── Actions ───

  const act = (action: string) => {
    hideTip();
    hidePreview();
    return api.dockAction(action).catch((e) => console.error(e));
  };

  function menu(key: string, el: Element, title: string, items: DockMenuItem[]) {
    hideTip();
    const r = el.getBoundingClientRect();
    api.openDockMenu(key, r.left + r.width / 2, { title, items });
  }

  const windowItems = (a: DockApp): DockMenuItem[] =>
    a.windows.map((w) => ({ label: w.title, action: `focus:${w.hwnd}`, close: `close:${w.hwnd}`, active: w.active, dim: w.minimized }));

  function clickApp(a: DockApp, el: Element) {
    if (!a.windows.length) act(`launch:${a.id}`);
    else if (a.windows.length === 1) act(`toggle:${a.windows[0].hwnd}`);
    else menu(`windows:${a.id}`, el, a.name, windowItems(a));
  }

  function appMenu(a: DockApp, el: Element) {
    const list = windowItems(a);
    if (list.length) list.push({ sep: true });
    list.push({ label: a.windows.length ? "Nouvelle fenêtre" : "Ouvrir", icon: "plus", action: `launch:${a.id}` });
    list.push(
      a.pinned
        ? { label: "Détacher de la barre", icon: "x", action: `unpin:${a.id}` }
        : { label: "Épingler à la barre", icon: "star", action: `pin:${a.id}` },
    );
    if (a.windows.length)
      list.push({ label: a.windows.length > 1 ? "Fermer toutes les fenêtres" : "Fermer la fenêtre", icon: "trash", action: `closeall:${a.id}`, danger: true });
    menu(`app:${a.id}`, el, a.name, list);
  }

  function barMenu(el: Element) {
    menu("bar", el, "Barre des tâches", [
      { label: "Réglages de la barre", icon: "settings", action: "page:dock" },
      { label: "Ouvrir Kiosky", icon: "calc", action: "main" },
      { label: "Centre de contrôle", icon: "volume", action: "control" },
      ...(replace && main ? [{ label: "Montrer la barre de Windows", icon: "up_small", action: "wintaskbar" }] : []),
      { sep: true },
      { label: "Masquer la barre", icon: "x", action: "hide" },
      // L'icône de Kiosky est dans la barre de Windows : sans elle, il faut pouvoir quitter d'ici.
      ...(replace ? [{ label: "Quitter Kiosky", icon: "power", action: "quit" }] : []),
    ]);
  }

  async function clickItem(id: string, el: Element) {
    if (id === "cpu" || id === "ram") return act("page:monitor");
    if (id === "clock") return act("control");
    const list: DockMenuItem[] = [];
    if (id === "projects") {
      const [projects, s] = await Promise.all([api.getProjects().catch(() => []), api.getSettings()]);
      const fav = new Set(s.project_favorites);
      const opened = s.project_opened;
      projects.sort(
        (a, b) =>
          Number(fav.has(b.path)) - Number(fav.has(a.path)) ||
          (opened[b.path] ?? 0) - (opened[a.path] ?? 0) ||
          b.modified - a.modified,
      );
      for (const p of projects.slice(0, 10))
        list.push({ label: p.name, hint: p.branch ?? "", icon: fav.has(p.path) ? "star" : "code", action: `project:${p.editor}|${p.path}` });
      if (!projects.length) list.push({ label: "Aucun projet trouvé pour l'instant" });
      list.push({ sep: true }, { label: "Tous les projets", icon: "folder", action: "page:projects" });
      return menu(id, el, "Projets", list);
    }
    if (id === "docker") {
      if (!docker?.running) list.push({ label: "Docker n'est pas lancé" });
      else if (!running.length) list.push({ label: "Aucun conteneur en cours" });
      for (const c of running.slice(0, 10))
        list.push({
          label: c.name,
          hint: c.ports.length ? `localhost:${c.ports[0]}` : "",
          icon: "box",
          action: c.ports.length ? `open:http://localhost:${c.ports[0]}` : "page:containers",
        });
      list.push({ sep: true }, { label: "Tous les conteneurs", icon: "box", action: "page:containers" });
      return menu(id, el, "Docker", list);
    }
    if (id === "ports") {
      for (const p of ports.slice(0, 12))
        list.push({ label: `localhost:${p.port}`, hint: strip(p.process), icon: "globe", action: `open:http://localhost:${p.port}` });
      if (!ports.length) list.push({ label: "Aucun serveur local en écoute" });
      list.push({ sep: true }, { label: "Tous les ports", icon: "plug", action: "page:ports" });
      return menu(id, el, "Serveurs locaux", list);
    }
    if (id === "ssh") {
      const [ssh, s] = await Promise.all([api.getSsh().catch(() => null), api.getSettings()]);
      const verb = ssh?.vscode ? "sshprojcode" : "sshproj";
      for (const p of s.ssh_projects.slice(0, 6))
        list.push({ label: p.name, hint: p.host, icon: "code", action: `${verb}:${p.host}|${p.path}` });
      if (list.length) list.push({ sep: true });
      const hosts = (ssh?.blocks ?? [])
        .filter((b) => b.kind === "host")
        .flatMap((b) => b.patterns.split(/\s+/))
        .filter((h) => h && !/[*?!]/.test(h));
      for (const h of hosts.slice(0, 10)) list.push({ label: h, icon: "terminal", action: `ssh:${h}` });
      if (!hosts.length) list.push({ label: "Aucun serveur enregistré" });
      list.push({ sep: true }, { label: "Serveurs, clés et tunnels", icon: "key", action: "page:ssh" });
      return menu(id, el, "SSH", list);
    }
  }

  /** Les clics vont à l'application, qui ouvre elle-même son menu ou sa fenêtre. */
  function clickTray(t: TrayIcon, button: string) {
    hideTip();
    hidePreview();
    api.dockTrayClick(t.id, button).catch((e) => console.error(e));
  }

  function oncontextmenu(e: MouseEvent) {
    e.preventDefault();
    const icon = (e.target as Element).closest<HTMLElement>("[data-tray]");
    const t = icon && tray.find((x) => x.id === Number(icon.dataset.tray));
    if (t) return clickTray(t, "right");
    const el = (e.target as Element).closest<HTMLElement>("[data-app]");
    const a = el && apps.find((x) => x.id === el.dataset.app);
    if (a) appMenu(a, el);
    else barMenu((e.target as Element).closest("button") ?? modsEl);
  }

  /** Clic du milieu : une nouvelle fenêtre, comme dans Windows. */
  function onauxclick(e: MouseEvent, a: DockApp) {
    if (e.button === 1) act(`launch:${a.id}`);
  }

  // ─── Infobulles ───

  let tipKey: string | null = null;
  let tipEl: HTMLElement | null = null;
  let tipTimer: ReturnType<typeof setTimeout> | undefined;
  let tipShown = "";

  /** Application dont l'aperçu a été demandé en dernier, et milieu de son bouton */
  let previewed = "";
  let previewX = 0;

  function hidePreview() {
    if (previewed) api.hidePreview();
    previewed = "";
  }

  function hideTip() {
    clearTimeout(tipTimer);
    tipKey = null;
    if (tipShown) api.hideTip();
    tipShown = "";
  }

  function sendTip() {
    // Une application ouverte montre ses fenêtres plutôt que son nom.
    const a = apps.find((x) => `app:${x.id}` === tipKey);
    if (a?.windows.length && tipEl) {
      if (tipShown) api.hideTip();
      tipShown = "";
      const r = tipEl.getBoundingClientRect();
      previewed = a.id;
      previewX = r.left + r.width / 2;
      return void api.showPreview(a.id, previewX);
    }
    hidePreview();
    const text = tipKey && tipText(tipKey);
    if (!text || !tipEl) return;
    tipShown = text;
    const r = tipEl.getBoundingClientRect();
    api.showTip(text, r.left, r.width);
  }

  function onpointerover(e: PointerEvent) {
    const el = (e.target as Element).closest<HTMLElement>("[data-tip]");
    const key = el?.dataset.tip ?? null;
    if (key === tipKey) return;
    const open = !!tipShown || !!previewed;
    if (!key) return hideTip();
    clearTimeout(tipTimer);
    tipKey = key;
    tipEl = el;
    tipTimer = setTimeout(sendTip, open ? 0 : key.startsWith("app:") ? 250 : 450);
  }

  const pct = (v: number) => `${Math.round(v)} %`;
  const strip = (n: string) => n.replace(/\.exe$/i, "");
  const memPct = $derived(sample?.mem_total ? (sample.mem_used / sample.mem_total) * 100 : 0);
  const level = (v: number) => (v >= 90 ? "bad" : v >= 70 ? "warn" : "");
  const time = $derived(now.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" }));
  const left = $derived.by(() => {
    const s = Math.max(0, Math.ceil((timer.ends - now.getTime()) / 1000));
    const p = (n: number) => String(n).padStart(2, "0");
    return s >= 3600 ? `${Math.floor(s / 3600)} h ${p(Math.floor(s / 60) % 60)}` : `${p(Math.floor(s / 60))}:${p(s % 60)}`;
  });
  const date = $derived(now.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" }));

  function tipText(key: string): string {
    const a = apps.find((x) => `app:${x.id}` === key);
    if (a) return a.windows.length === 1 ? `${a.name}\n${a.windows[0].title}` : a.windows.length ? `${a.name}\n${a.windows.length} fenêtres` : a.name;
    if (key.startsWith("tray:")) return tray.find((t) => `tray:${t.id}` === key)?.tip ?? "";
    switch (key) {
      case "start":
        return "Applications et recherche";
      case "projects":
        return "Projets";
      case "docker":
        return !docker?.running ? "Docker n'est pas lancé" : `Conteneurs en cours : ${running.length} sur ${docker.containers.length}`;
      case "ports":
        return ports.length ? `Serveurs locaux\n\n${ports.slice(0, 8).map((p) => `${p.port}\t${strip(p.process)}`).join("\n")}` : "Aucun serveur local";
      case "ssh":
        return tunnels.length ? `SSH\nTunnels ouverts : ${tunnels.length}` : "SSH";
      case "cpu":
        return `Processeur : ${sample ? pct(sample.cpu) : "…"}` + (top?.cpu.length ? "\n\n" + top.cpu.slice(0, 3).map((g) => `${strip(g.name)}\t${pct(g.cpu)}`).join("\n") : "");
      case "ram":
        return `Mémoire : ${sample ? `${fmtBytes(sample.mem_used)} sur ${fmtBytes(sample.mem_total)}` : "…"}` + (top?.mem.length ? "\n\n" + top.mem.slice(0, 3).map((g) => `${strip(g.name)}\t${fmtBytes(g.mem)}`).join("\n") : "");
      case "timer":
        return timer.done ? "Minuteur terminé" : "Minuteur";
      case "wintaskbar":
        return "Barre de Windows\nWi-Fi, volume, icônes de notification";
      case "battery":
        return battery ? `Batterie : ${battery.percent} %\n${battery.charging ? "Branchée sur secteur" : "Sur batterie"}` : "";
      case "clock":
        return now.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
    }
    return "";
  }
</script>

<svelte:window {oncontextmenu} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="dock" class:full {onpointerover} onpointerleave={hideTip}>
  <div class="start" bind:this={startEl}>
    <button class="app" data-tip="start" aria-label="Applications et recherche" onclick={() => act("start")}><Icon name="apps" size={20} /></button>
    <span class="split"></span>
  </div>

  <div class="apps" bind:this={appsEl}>
    {#each apps as a (a.id)}
      <button
        class="app"
        class:active={a.windows.some((w) => w.active)}
        data-app={a.id}
        data-tip={`app:${a.id}`}
        aria-label={a.name}
        transition:grow
        onclick={(e) => clickApp(a, e.currentTarget)}
        onauxclick={(e) => onauxclick(e, a)}
      >
        {#if icons[a.id]}<img src={icons[a.id]} alt="" draggable="false" />{:else}<span class="letter">{a.name.slice(0, 1).toUpperCase()}</span>{/if}
        {#if a.windows.length}<span class="mark" class:many={a.windows.length > 1}></span>{/if}
      </button>
    {/each}
  </div>

  <div class="mods" bind:this={modsEl}>
    {#if items.length || timer.ends}<span class="split"></span>{/if}
    {#if timer.ends}
      <button class="mod timer" class:done={timer.done} data-tip="timer" onclick={() => act("control")}><Icon name="clock" size={18} /><b>{timer.done ? "Terminé" : left}</b></button>
    {/if}
    {#each items as id (id)}
      {#if id === "clock"}
        <button class="mod clock" data-tip="clock" onclick={() => act("control")}><b>{time}</b><span>{date}</span></button>
      {:else if id === "battery"}
        {#if battery?.present}
          <button class="mod" class:low={battery.percent <= 15 && !battery.charging} data-tip="battery" aria-label="Batterie" onclick={() => act("control")}>
            {#if battery.charging}<Icon name="bolt" size={14} />{/if}
            <span class="cell"><span style:width={`${battery.percent}%`}></span></span>
            <b>{battery.percent} %</b>
          </button>
        {/if}
      {:else if id === "cpu" || id === "ram"}
        {@const v = id === "cpu" ? (sample?.cpu ?? 0) : memPct}
        <button class="mod gauge {level(v)}" data-tip={id} onclick={(e) => clickItem(id, e.currentTarget)}>
          <span class="line"><span>{id.toUpperCase()}</span><b>{sample ? pct(v) : "…"}</b></span>
          <span class="track"><span style:width={`${Math.min(100, v)}%`}></span></span>
        </button>
      {:else}
        {@const count = id === "docker" ? running.length : id === "ports" ? ports.length : id === "ssh" ? tunnels.length : 0}
        <button class="mod" data-tip={id} aria-label={DOCK_ITEMS.find((d) => d.id === id)?.label} onclick={(e) => clickItem(id, e.currentTarget)}>
          <Icon name={DOCK_ITEMS.find((d) => d.id === id)?.icon ?? ""} size={18} />
          {#if count}<b>{count}</b>{/if}
        </button>
      {/if}
    {/each}
    {#if tray.length}
      <span class="split"></span>
      {#each tray as t (t.id)}
        <button
          class="tray"
          data-tray={t.id}
          data-tip={`tray:${t.id}`}
          aria-label={t.tip || "Icône de notification"}
          onclick={(e) => clickTray(t, e.detail === 2 ? "double" : "left")}
          onauxclick={(e) => e.button === 1 && clickTray(t, "middle")}><img src={t.image} alt="" draggable="false" /></button
        >
      {/each}
    {/if}
    {#if replace && main}
      <button class="mod" data-tip="wintaskbar" aria-label="Montrer la barre de Windows" onclick={() => act("wintaskbar")}><Icon name="up_small" size={18} /></button>
    {/if}
  </div>
</div>

<style>
  /* La barre remplit la fenêtre ; ses coins arrondis sont dessinés par Windows. */
  .dock {
    display: flex;
    align-items: center;
    width: 100vw;
    height: 100vh;
    padding: 0 6px;
    background: var(--window);
    border: 1px solid var(--stroke);
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
    cursor: default;
  }
  .start,
  .mods {
    display: flex;
    align-items: center;
    flex: none;
    gap: 2px;
  }
  .full .mods {
    margin-left: auto;
  }
  .apps {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .split {
    flex: none;
    width: 1px;
    height: 24px;
    margin: 0 6px;
    background: var(--stroke-strong);
  }
  button {
    border: none;
    background: transparent;
    cursor: default;
    transition: background 0.12s;
  }
  button:hover {
    background: var(--fill-hover);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .app {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 44px;
    height: 44px;
    padding: 0 0 2px;
    border-radius: 8px;
  }
  .app.active {
    background: var(--fill-hover);
  }
  .app:active img {
    transform: scale(0.88);
  }
  .app img {
    width: 28px;
    height: 28px;
    transition: transform 0.1s;
  }
  .letter {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
  /* Trait sous l'icône : ouverte, plusieurs fenêtres (plus long), active (en couleur) */
  .mark {
    position: absolute;
    bottom: 1px;
    width: 6px;
    height: 3px;
    border-radius: 2px;
    background: var(--text-3);
    transition: width 0.15s;
  }
  .mark.many {
    width: 12px;
  }
  .active .mark {
    width: 18px;
    background: var(--accent);
  }
  .mod {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: 36px;
    height: 40px;
    padding: 0 9px;
    border-radius: 8px;
    font-size: 12px;
  }
  .mod b {
    font-weight: 600;
  }
  .tray {
    display: grid;
    place-items: center;
    width: 30px;
    height: 40px;
    border-radius: 8px;
  }
  .tray img {
    width: 18px;
    height: 18px;
  }
  .gauge {
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
    width: 72px;
  }
  .line {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
  }
  .line span {
    color: var(--text-2);
  }
  .track {
    height: 3px;
    border-radius: 2px;
    background: var(--stroke-strong);
    overflow: hidden;
  }
  .track span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  .warn .track span {
    background: var(--warn);
  }
  .bad .track span {
    background: var(--bad);
  }
  /* Pile : un cadre, son niveau, et le plot à droite */
  .cell {
    position: relative;
    width: 24px;
    height: 12px;
    padding: 2px;
    border: 1px solid var(--text-2);
    border-radius: 3px;
  }
  .cell::after {
    content: "";
    position: absolute;
    top: 3px;
    right: -3px;
    width: 2px;
    height: 4px;
    border-radius: 0 1px 1px 0;
    background: var(--text-2);
  }
  .cell span {
    display: block;
    height: 100%;
    border-radius: 1px;
    background: var(--text);
  }
  .low b {
    color: var(--bad);
  }
  .low .cell span {
    background: var(--bad);
  }
  .timer b {
    min-width: 40px;
    font-variant-numeric: tabular-nums;
  }
  .timer.done,
  .timer.done b {
    color: var(--bad);
  }
  .clock {
    flex-direction: column;
    align-items: flex-end;
    gap: 1px;
    width: 92px;
    white-space: nowrap;
  }
  .clock b {
    font-size: 13px;
  }
  .clock span {
    font-size: 11px;
    color: var(--text-2);
  }
</style>
