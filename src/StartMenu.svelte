<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import ConverterBox from "./lib/ConverterBox.svelte";
  import Icon from "./lib/Icon.svelte";
  import { api, type StartApp } from "./lib/api";

  // Menu des applis : la recherche de la palette ; champ vide, la grille des applications.

  const COLS = 6;
  const collator = new Intl.Collator("fr", { sensitivity: "base", numeric: true });

  let apps = $state<StartApp[]>([]);
  let counts = $state<Record<string, number>>({});
  let pins = $state<string[]>([]);
  let icons = $state<Record<string, string>>({});
  /** Case choisie au clavier (-1 : aucune) */
  let selected = $state(-1);
  let confirming = $state("");
  let error = $state("");
  let menu = $state<{ app: StartApp; x: number; y: number } | null>(null);
  let grid = $state<HTMLDivElement>();

  const top = $derived(
    apps
      .filter((a) => counts[a.action])
      .sort((a, b) => counts[b.action] - counts[a.action])
      .slice(0, COLS),
  );
  const tiles = $derived([...top, ...apps]);

  async function load() {
    const [list, s] = await Promise.all([api.getStartApps(), api.getSettings()]);
    apps = list.sort((a, b) => collator.compare(a.name, b.name));
    counts = s.launch_counts;
    pins = s.dock_pins.map((p) => p.id);
    const missing = apps.map((a) => a.action).filter((a) => !(a in icons));
    // Par paquets : les premières icônes n'attendent pas les dernières.
    for (let i = 0; i < missing.length; i += 24) {
      const got = await api.getIcons(missing.slice(i, i + 24)).catch(() => ({}));
      icons = { ...icons, ...got };
    }
  }

  onMount(() => {
    // Prêt avant la première ouverture : au lancement, la liste met une ou deux secondes à arriver.
    let retry: ReturnType<typeof setTimeout>;
    const first = () => load().finally(() => apps.length || (retry = setTimeout(first, 500)));
    first();
    const un = listen("palette-open", () => {
      selected = -1;
      confirming = error = "";
      menu = null;
      grid?.scrollTo(0, 0);
      load();
    });
    return () => {
      clearTimeout(retry);
      un.then((f) => f());
    };
  });

  const close = () => api.hideStartMenu();

  async function run(action: string) {
    menu = null;
    error = "";
    try {
      await api.runAction(action);
      close();
    } catch (e) {
      error = String(e);
    }
  }

  async function pin(a: StartApp) {
    menu = null;
    try {
      await api.dockAction(`${pins.includes(a.action) ? "unpin" : "pin"}:${a.action}`);
      pins = (await api.getSettings()).dock_pins.map((p) => p.id);
    } catch (e) {
      error = String(e);
    }
  }

  /** Redémarrer et arrêter demandent un second clic. */
  function power(action: string, confirm: boolean) {
    if (confirm && confirming !== action) return void (confirming = action);
    confirming = "";
    run(action);
  }

  function openMenu(e: MouseEvent, app: StartApp) {
    e.preventDefault();
    menu = { app, x: Math.min(e.clientX, window.innerWidth - 230), y: Math.min(e.clientY, window.innerHeight - 90) };
  }

  /** Touches du champ de recherche quand il est vide. true : traitée ici. */
  function onkey(e: KeyboardEvent): boolean {
    if (e.key === "Escape" && menu) {
      menu = null;
      return true;
    }
    if (e.key === "Enter") {
      if (selected >= 0) run(tiles[selected].action);
      return true;
    }
    const n = tiles.length;
    if (!n) return false;
    // La première rangée peut être incomplète : la grille complète commence à `top.length`.
    const t = top.length;
    let next = selected;
    if (e.key === "ArrowRight" && selected >= 0) next = selected + 1;
    else if (e.key === "ArrowLeft" && selected >= 0) next = selected - 1;
    else if (e.key === "ArrowDown") next = selected < 0 ? 0 : selected < t ? t + selected : selected + COLS;
    else if (e.key === "ArrowUp") next = selected >= t && selected - t < COLS ? (t ? Math.min(selected - t, t - 1) : -1) : selected < t ? -1 : selected - COLS;
    else return false;
    selected = Math.min(next, n - 1);
    tick().then(() => grid?.querySelector(".sel")?.scrollIntoView({ block: "nearest" }));
    return true;
  }
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} onclick={() => (menu = null)} />

{#snippet tile(a: StartApp, i: number)}
  <button class="tile" class:sel={i === selected} title={a.name} tabindex="-1" onclick={() => run(a.action)} oncontextmenu={(e) => openMenu(e, a)}>
    {#if icons[a.action]}<img src={icons[a.action]} alt="" draggable="false" />{:else}<span class="letter">{a.name.slice(0, 1).toUpperCase()}</span>{/if}
    <span class="name">{a.name}</span>
  </button>
{/snippet}

<div class="start">
  <ConverterBox palette onclose={close} onidlekey={onkey}>
    {#snippet idle()}
      <div class="apps" bind:this={grid}>
        {#if top.length}
          <h2>Les plus utilisées</h2>
          <div class="grid">{#each top as a, i (a.action)}{@render tile(a, i)}{/each}</div>
        {/if}
        <h2>Toutes les applications</h2>
        <div class="grid">{#each apps as a, i (a.action)}{@render tile(a, top.length + i)}{/each}</div>
        {#if !apps.length}<p class="muted small">Lecture des applications…</p>{/if}
      </div>
    {/snippet}
  </ConverterBox>

  <footer>
    <span class="msg">{error}</span>
    <button class="btn ghost" onclick={() => run("page:settings")}><Icon name="settings" size={15} /> Réglages</button>
    <span class="grow"></span>
    <button class="btn ghost" onclick={() => power("system:lock", false)}><Icon name="lock" size={15} /> Verrouiller</button>
    <button class="btn ghost" onclick={() => power("system:sleep", false)}><Icon name="moon" size={15} /> Veille</button>
    <button class="btn ghost" class:bad={confirming === "system:restart"} onclick={() => power("system:restart", true)}>
      <Icon name="refresh" size={15} /> {confirming === "system:restart" ? "Confirmer ?" : "Redémarrer"}
    </button>
    <button class="btn ghost" class:bad={confirming === "system:shutdown"} onclick={() => power("system:shutdown", true)}>
      <Icon name="power" size={15} /> {confirming === "system:shutdown" ? "Confirmer ?" : "Arrêter"}
    </button>
  </footer>

  {#if menu}
    {@const a = menu.app}
    <div class="menu" style:left={`${menu.x}px`} style:top={`${menu.y}px`}>
      <button onclick={() => run(a.action)}><Icon name="plus" size={15} /> Ouvrir</button>
      <button onclick={() => pin(a)}>
        <Icon name={pins.includes(a.action) ? "x" : "star"} size={15} />
        {pins.includes(a.action) ? "Détacher de la barre" : "Épingler à la barre"}
      </button>
    </div>
  {/if}
</div>

<style>
  .start {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--window);
  }
  .start > :global(.box) {
    flex: 1;
  }
  .apps {
    flex: 1;
    min-height: 0;
    padding: 4px 14px 14px;
    overflow-y: auto;
  }
  h2 {
    margin: 12px 8px 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-3);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 2px;
  }
  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 10px 4px 8px;
    border: none;
    border-radius: 8px;
    background: transparent;
    cursor: default;
  }
  .tile:hover,
  .tile.sel {
    background: var(--fill-hover);
  }
  .tile.sel {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .tile img,
  .letter {
    width: 32px;
    height: 32px;
  }
  .letter {
    display: grid;
    place-items: center;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
  .name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    max-width: 100%;
    overflow: hidden;
    font-size: 12px;
    line-height: 1.3;
    text-align: center;
    overflow-wrap: anywhere;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 6px 10px;
    border-top: 1px solid var(--stroke);
  }
  footer .btn {
    padding: 0 10px;
    font-size: 12.5px;
  }
  .grow {
    flex: 1;
  }
  .bad,
  .msg {
    color: var(--bad);
  }
  .msg:not(:empty) {
    max-width: 200px;
    font-size: 12px;
  }
  .menu {
    position: fixed;
    width: 220px;
    padding: 5px;
    border: 1px solid var(--stroke-strong);
    border-radius: 8px;
    background: var(--window);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.25);
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 32px;
    padding: 0 10px;
    border: none;
    border-radius: 5px;
    background: transparent;
    font-size: 13px;
  }
  .menu button:hover {
    background: var(--fill-hover);
  }
</style>
