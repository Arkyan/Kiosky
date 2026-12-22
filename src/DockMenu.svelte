<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./lib/Icon.svelte";
  import { api, type DockMenuItem } from "./lib/api";

  // Menu de la barre des tâches : Rust le place au-dessus de l'élément cliqué et le ferme quand il
  // perd le focus.
  let title = $state("");
  let items = $state<DockMenuItem[]>([]);
  let box: HTMLDivElement;

  const place = () => api.placeDockMenu(box.offsetWidth, box.offsetHeight);

  onMount(() => {
    const un = listen<{ title: string; items: DockMenuItem[] }>("dock-menu", async (e) => {
      ({ title, items } = e.payload);
      await tick();
      await place();
      box.querySelector("button")?.focus();
    });
    // La largeur de la fenêtre peut changer celle du texte, donc la hauteur : on suit.
    const watch = new ResizeObserver(place);
    watch.observe(box);
    return () => {
      watch.disconnect();
      un.then((f) => f());
    };
  });

  const run = (action: string) => api.dockAction(action).catch((e) => show(String(e)));

  /** Une action qui échoue rouvre le menu sur son message. */
  function show(message: string) {
    api.openDockMenu("error", window.outerWidth / 2, { title: "Action impossible", items: [{ label: message }] });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") return api.closeDockMenu();
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const list = [...box.querySelectorAll<HTMLButtonElement>("button.main")];
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    list[(i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length]?.focus();
  }
</script>

<svelte:window {onkeydown} oncontextmenu={(e) => e.preventDefault()} />

<div class="menu" bind:this={box}>
  <div class="title">{title}</div>
  {#each items as it}
    {#if it.sep}
      <div class="sep"></div>
    {:else if it.action}
      <div class="row" class:active={it.active} class:dim={it.dim} class:danger={it.danger}>
        <button class="main" onclick={() => run(it.action!)}>
          {#if it.icon}<Icon name={it.icon} size={15} />{/if}
          <span class="label">{it.label}</span>
          {#if it.hint}<span class="hint">{it.hint}</span>{/if}
        </button>
        {#if it.close}
          <button class="close" aria-label="Fermer la fenêtre" onclick={() => run(it.close!)}><Icon name="x" size={13} /></button>
        {/if}
      </div>
    {:else}
      <div class="note">{it.label}</div>
    {/if}
  {/each}
</div>

<style>
  .menu {
    display: inline-block;
    min-width: 220px;
    max-width: 340px;
    padding: 6px;
    background: var(--window);
    font-size: 13px;
    cursor: default;
  }
  .title {
    padding: 4px 10px 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sep {
    height: 1px;
    margin: 5px 8px;
    background: var(--stroke);
  }
  .note {
    padding: 6px 10px;
    color: var(--text-2);
  }
  .row {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .row:hover,
  .row:focus-within {
    background: var(--fill-hover);
  }
  button {
    border: none;
    background: transparent;
    outline: none;
    cursor: default;
  }
  .main {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    text-align: left;
  }
  .main :global(svg) {
    flex: none;
    color: var(--text-2);
  }
  .label {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .hint {
    flex: none;
    max-width: 130px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 11.5px;
    color: var(--text-3);
  }
  .active .label {
    font-weight: 600;
  }
  .dim .label {
    color: var(--text-2);
  }
  .danger .main,
  .danger .main :global(svg) {
    color: var(--bad);
  }
  .close {
    display: grid;
    place-items: center;
    flex: none;
    width: 26px;
    height: 26px;
    margin-right: 3px;
    border-radius: 5px;
    color: var(--text-2);
  }
  .close:hover,
  .close:focus-visible {
    background: var(--bad);
    color: var(--window);
  }
</style>
