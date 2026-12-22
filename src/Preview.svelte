<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./lib/Icon.svelte";
  import { api, type PreviewWindow } from "./lib/api";

  // Aperçus des fenêtres d'une application. Les images sont peintes par Windows dans les cadres
  // vides (preview.rs) : rien ne doit être dessiné à cet endroit.

  const HEIGHT = 124;
  let id = $state("");
  let windows = $state<PreviewWindow[]>([]);
  let icon = $state("");
  let box: HTMLDivElement;
  let last = 0;
  const icons: Record<string, string> = {};

  /** Beaucoup de fenêtres : des cadres plus petits, pour tenir à l'écran. */
  const zoom = $derived(Math.min(1, 6 / Math.max(1, windows.length)));

  function size(w: PreviewWindow) {
    if (!w.width || !w.height) return { width: 200 * zoom, height: HEIGHT * zoom };
    const k = Math.min((HEIGHT * zoom) / w.height, (230 * zoom) / w.width, 1);
    return { width: w.width * k, height: w.height * k };
  }

  onMount(() => {
    const un = listen<{ id: string; windows: PreviewWindow[] }>("preview", async (e) => {
      const request = ++last;
      // L'icône d'abord : tout change d'un coup, sans montrer celle de l'application précédente.
      const next = e.payload.id;
      icons[next] ??= (await api.getIcons([next]).catch(() => ({}) as Record<string, string>))[next] ?? "";
      if (request !== last) return; // une autre a été survolée entre-temps
      ({ id, windows } = e.payload);
      icon = icons[next];
      await tick();
      const slots = [...box.querySelectorAll<HTMLElement>("[data-hwnd]")].map((el) => {
        const r = el.getBoundingClientRect();
        return { hwnd: Number(el.dataset.hwnd), x: r.left, y: r.top, width: r.width, height: r.height };
      });
      api.placePreview(id, box.offsetWidth, box.offsetHeight, slots);
    });
    return () => void un.then((f) => f());
  });

  function focus(w: PreviewWindow) {
    api.hidePreview();
    api.dockAction(`focus:${w.hwnd}`).catch((e) => console.error(e));
  }

  function close(e: MouseEvent, w: PreviewWindow) {
    e.stopPropagation();
    // La barre redemande l'aperçu quand la fenêtre a disparu de sa liste.
    api.dockAction(`close:${w.hwnd}`).catch((err) => console.error(err));
  }
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} />

<div class="preview" bind:this={box}>
  {#each windows as w (w.hwnd)}
    {@const s = size(w)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="card" style:width={`${Math.max(s.width, 130) + 16}px`} onclick={() => focus(w)}>
      <div class="head">
        {#if icon}<img src={icon} alt="" />{/if}
        <span>{w.title}</span>
        <button aria-label="Fermer la fenêtre" title="Fermer la fenêtre" onclick={(e) => close(e, w)}><Icon name="x" size={13} /></button>
      </div>
      <div class="stage" style:height={`${HEIGHT * zoom}px`}>
        {#if w.width}
          <div data-hwnd={w.hwnd} style:width={`${s.width}px`} style:height={`${s.height}px`}></div>
        {:else if icon}
          <img class="big" src={icon} alt="" />
        {/if}
      </div>
    </div>
  {/each}
</div>

<style>
  .preview {
    display: inline-flex;
    gap: 4px;
    padding: 6px;
    background: var(--window);
  }
  .card {
    flex: none;
    padding: 6px 8px 8px;
    border-radius: 6px;
    cursor: default;
  }
  .card:hover {
    background: var(--fill-hover);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 26px;
    margin-bottom: 4px;
    font-size: 12px;
  }
  .head img {
    width: 16px;
    height: 16px;
  }
  .head span {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .head button {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-2);
  }
  .head button:hover {
    background: var(--bad);
    color: var(--window);
  }
  .stage {
    display: grid;
    place-items: center;
  }
  .big {
    width: 40px;
    height: 40px;
  }
</style>
