<script lang="ts">
  import Icon from "../lib/Icon.svelte";
  import PageHeader from "../lib/PageHeader.svelte";
  import Toggle from "../lib/Toggle.svelte";
  import { api } from "../lib/api";
  import { DOCK_ITEMS } from "../lib/dock";
  import { store, saveSettings } from "../lib/settings.svelte";

  const s = $derived(store.s!);
  let icons = $state<Record<string, string>>({});
  let message = $state("");
  let error = $state("");
  let importing = $state(false);

  $effect(() => {
    const ids = s.dock_pins.map((p) => p.id);
    if (ids.length) api.getIcons(ids).then((r) => (icons = r)).catch(() => {});
  });

  /** Éléments affichés dans leur ordre, puis les autres. */
  const items = $derived([
    ...s.dock_items.map((id) => DOCK_ITEMS.find((d) => d.id === id)).filter((d) => !!d),
    ...DOCK_ITEMS.filter((d) => !s.dock_items.includes(d.id)),
  ]);

  function toggleItem(id: string, on: boolean) {
    const cur = s.dock_items.filter((x) => x !== id);
    s.dock_items = on ? [...cur, id] : cur;
    saveSettings(0);
  }

  function move<T>(list: T[], i: number, d: number) {
    const j = i + d;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    saveSettings(0);
  }

  function unpin(i: number) {
    s.dock_pins.splice(i, 1);
    saveSettings(0);
  }

  async function importPins() {
    importing = true;
    error = message = "";
    try {
      const n = await api.importDockPins();
      message = n ? `${n} ${n > 1 ? "applications ajoutées" : "application ajoutée"}.` : "Rien de nouveau à reprendre.";
    } catch (e) {
      error = String(e);
    }
    importing = false;
  }
</script>

<PageHeader title="Barre des tâches" subtitle="Tes applications, tes fenêtres et tes outils de dev, dans une barre en bas de l'écran." />

{#if error}<div class="banner error">{error}</div>{/if}

<div class="card group">
  <div class="row">
    <div class="grow">
      <div class="strong">Afficher la barre</div>
      <div class="small muted">En bas de l'écran, {s.dock_replace ? "à la place de celle de Windows" : "juste au-dessus de celle de Windows"}.</div>
    </div>
    <Toggle checked={s.dock_enabled} label="Afficher la barre" onchange={(v) => { s.dock_enabled = v; saveSettings(0); }} />
  </div>
  <div class="row">
    <div class="grow">
      <div class="strong">Remplacer celle de Windows</div>
      <div class="small muted">La barre de Windows est masquée, et revient dès que Kiosky se ferme, même en cas de plantage. La flèche à droite de la barre la remontre un instant.</div>
    </div>
    <Toggle checked={s.dock_replace} label="Remplacer celle de Windows" onchange={(v) => { s.dock_replace = v; saveSettings(0); }} />
  </div>
  {#if s.dock_replace}
    <div class="row">
      <div class="grow">
        <div class="strong">Icônes de notification</div>
        <div class="small muted">Celles de tes applications (Discord, OneDrive…), à droite de la barre. Clics et menus fonctionnent comme dans la barre de Windows. Le Wi-Fi, le volume et la batterie sont dans le centre de contrôle.</div>
      </div>
      <Toggle checked={s.dock_tray} label="Icônes de notification" onchange={(v) => { s.dock_tray = v; saveSettings(0); }} />
    </div>
  {/if}
  <div class="row">
    <div class="grow">
      <div class="strong">Ouvrir le menu des applis avec la touche Windows</div>
      <div class="small muted">À la place du menu Démarrer, tant que la barre est affichée. Les autres raccourcis (Win+E, Win+L…) ne changent pas. Le menu s'ouvre aussi avec le premier bouton de la barre.</div>
    </div>
    <Toggle checked={s.dock_winkey} label="Ouvrir le menu des applis avec la touche Windows" onchange={(v) => { s.dock_winkey = v; saveSettings(0); }} />
  </div>
  <div class="row">
    <div class="grow">
      <div class="strong">Sur tous les écrans</div>
      <div class="small muted">Désactivé, seulement sur l'écran principal.</div>
    </div>
    <Toggle checked={s.dock_all_screens} label="Sur tous les écrans" onchange={(v) => { s.dock_all_screens = v; saveSettings(0); }} />
  </div>
  <div class="row">
    <div class="grow">
      <div class="strong">Pleine largeur</div>
      <div class="small muted">D'un bord à l'autre de l'écran, au lieu d'une barre centrée et détachée.</div>
    </div>
    <Toggle checked={s.dock_full} label="Pleine largeur" onchange={(v) => { s.dock_full = v; saveSettings(0); }} />
  </div>
  <div class="row">
    <div class="grow">
      <div class="strong">S'effacer devant les fenêtres</div>
      <div class="small muted">La barre se cache quand la fenêtre utilisée la recouvre. Amène la souris tout en bas de l'écran pour la revoir. Désactivé, les fenêtres agrandies s'arrêtent au-dessus de la barre{s.dock_replace ? "" : " si elle remplace celle de Windows"}.</div>
    </div>
    <Toggle checked={s.dock_hide} label="S'effacer devant les fenêtres" onchange={(v) => { s.dock_hide = v; saveSettings(0); }} />
  </div>
</div>

<div class="head">
  <h2>Applications épinglées</h2>
  {#if message}<span class="small muted">{message}</span>{/if}
  <button class="btn" disabled={importing} onclick={importPins}><Icon name="download" size={15} /> Reprendre celles de Windows</button>
</div>
<div class="card group">
  {#each s.dock_pins as p, i (p.id)}
    <div class="line">
      {#if icons[p.id]}<img src={icons[p.id]} alt="" />{:else}<Icon name="sparkle" size={18} />{/if}
      <span class="grow">{p.name}</span>
      <button class="mini" title="Plus à gauche" disabled={i === 0} onclick={() => move(s.dock_pins, i, -1)}><Icon name="up_small" size={14} /></button>
      <button class="mini" title="Plus à droite" disabled={i === s.dock_pins.length - 1} onclick={() => move(s.dock_pins, i, 1)}><Icon name="down_small" size={14} /></button>
      <button class="mini" title="Détacher" onclick={() => unpin(i)}><Icon name="x" size={14} /></button>
    </div>
  {:else}
    <div class="empty small muted">
      Aucune pour l'instant. Clic droit sur une application ouverte dans la barre, puis « Épingler à la barre ». Celles du
      Microsoft Store ne peuvent pas être reprises de Windows : épingle-les de cette façon.
    </div>
  {/each}
</div>

<h2>Éléments à droite</h2>
<div class="card group">
  {#each items as d (d.id)}
    {@const i = s.dock_items.indexOf(d.id)}
    <div class="line" class:off={i < 0}>
      <Toggle checked={i >= 0} label={d.label} onchange={(v) => toggleItem(d.id, v)} />
      <Icon name={d.icon} size={16} />
      <span class="grow">
        {d.label}{#if d.hint}<span class="small muted">&nbsp;· {d.hint}</span>{/if}
        {#if d.module && s.disabled_modules.includes(d.module)}<span class="small muted">&nbsp;· module désactivé dans les réglages</span>{/if}
      </span>
      <button class="mini" title="Plus à gauche" disabled={i <= 0} onclick={() => move(s.dock_items, i, -1)}><Icon name="up_small" size={14} /></button>
      <button class="mini" title="Plus à droite" disabled={i < 0 || i === s.dock_items.length - 1} onclick={() => move(s.dock_items, i, 1)}><Icon name="down_small" size={14} /></button>
    </div>
  {/each}
</div>

<style>
  .banner {
    margin-bottom: 12px;
  }
  .group {
    overflow: hidden;
  }
  .row,
  .line {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 14px 18px;
    border-bottom: 1px solid var(--stroke);
  }
  .line {
    gap: 12px;
    padding: 7px 14px 7px 18px;
    min-height: 42px;
  }
  .row:last-child,
  .line:last-child {
    border-bottom: none;
  }
  .line.off > .grow {
    opacity: 0.55;
  }
  .line img {
    width: 24px;
    height: 24px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .strong {
    font-weight: 600;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 22px 0 10px;
  }
  .head h2 {
    flex: 1;
    margin: 0;
  }
  h2 {
    margin: 24px 0 12px;
    font-size: 14px;
    font-weight: 600;
  }
  .empty {
    padding: 18px;
  }
  .mini {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
  }
  .mini:hover:not(:disabled) {
    background: var(--fill-hover);
    color: var(--text);
  }
  .mini:disabled {
    opacity: 0.25;
    cursor: default;
  }
</style>
