<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./lib/Icon.svelte";
  import { api, type Control, type Media, type Mic, type Timer } from "./lib/api";

  // Centre de contrôle, ouvert depuis l'heure de la barre des tâches.

  let ctl = $state<Control | null>(null);
  let volume = $state<{ volume: number; muted: boolean } | null>(null);
  let mic = $state<Mic | null>(null);
  let media = $state<Media | null>(null);
  let battery = $state<{ present: boolean; percent: number; charging: boolean } | null>(null);
  let timer = $state<Timer>({ ends: 0, total: 0, done: false });
  let now = $state(new Date());
  /** Mois affiché, en décalage par rapport au mois en cours */
  let shift = $state(0);
  let minutes = $state("");
  let error = $state("");
  let confirming = $state("");
  let busy = $state("");
  let open = false;
  /** Curseur en cours de déplacement : la relecture périodique ne doit pas le faire sauter. */
  let touched = 0;
  let box: HTMLDivElement;

  async function refresh() {
    const quiet = Date.now() - touched > 1500;
    const [c, v, m, md, b] = await Promise.all([
      api.getControl().catch(() => null),
      api.getVolume().catch(() => null),
      api.getMic().catch(() => null),
      api.getMedia().catch(() => null),
      api.getBattery().catch(() => null),
    ]);
    if (quiet && Date.now() - touched > 1500) {
      if (!busy) ctl = c;
      volume = v;
      mic = m;
    }
    media = md;
    battery = b;
  }

  onMount(() => {
    refresh();
    api.getTimer().then((t) => (timer = t));
    const ticks = [setInterval(() => open && (now = new Date()), 500), setInterval(() => open && refresh(), 2000)];
    const uns = [
      listen("palette-open", () => {
        open = true;
        shift = 0;
        now = new Date();
        error = confirming = "";
        refresh();
      }),
      listen<Timer>("timer", (e) => (timer = e.payload)),
      listen<boolean>("mic-changed", (e) => mic && (mic = { ...mic, muted: e.payload })),
    ];
    const watch = new ResizeObserver(() => api.fitControl(box.offsetHeight));
    watch.observe(box);
    return () => {
      ticks.forEach(clearInterval);
      watch.disconnect();
      uns.forEach((u) => u.then((f) => f()));
    };
  });

  const attempt = (p: Promise<unknown>) =>
    p.then(
      () => (error = ""),
      (e) => (error = String(e)),
    );

  /** Un envoi à la fois, et toujours la dernière valeur : un curseur en émet des dizaines par seconde. */
  function slider(send: (v: number) => Promise<void>) {
    let next: number | null = null;
    let running = false;
    return async (v: number) => {
      touched = Date.now();
      next = v;
      if (running) return;
      running = true;
      while (next !== null) {
        const value: number = next;
        next = null;
        await attempt(send(value));
      }
      running = false;
    };
  }
  const sendVolume = slider((v) => api.setMasterVolume(v));
  const sendMic = slider((v) => api.setMicVolume(v));
  const sendLight = slider((v) => api.setBrightness(v));

  async function toggleRadio(kind: "wifi" | "bluetooth") {
    if (!ctl || busy) return;
    const on = !ctl[kind];
    busy = kind;
    await attempt(api.setRadio(kind, on));
    busy = "";
    if (!error) ctl = { ...ctl, [kind]: on, wifi_name: kind === "wifi" ? "" : ctl.wifi_name };
    touched = Date.now(); // l'état lu juste après est parfois encore l'ancien
  }

  function toggleMic() {
    if (!mic) return;
    touched = Date.now();
    mic = { ...mic, muted: !mic.muted };
    attempt(api.setMicMute(mic.muted));
  }

  function toggleMute() {
    if (!volume) return;
    touched = Date.now();
    volume = { ...volume, muted: !volume.muted };
    attempt(api.setMasterMute(volume.muted));
  }

  async function play(action: "toggle" | "next" | "prev") {
    await attempt(api.mediaControl(action));
    setTimeout(async () => (media = await api.getMedia().catch(() => null)), 300);
  }

  async function run(action: string, confirm = false) {
    if (confirm && confirming !== action) return void (confirming = action);
    confirming = "";
    await attempt(api.runAction(action));
    if (!error) api.hideControl();
  }

  // ─── Minuteur ───

  const left = $derived(Math.max(0, Math.ceil((timer.ends - now.getTime()) / 1000)));

  function start(min: number) {
    if (!(min > 0)) return;
    now = new Date();
    attempt(api.setTimer(Math.round(Math.min(min, 1440) * 60)));
    minutes = "";
  }

  function clock(s: number): string {
    const p = (n: number) => String(n).padStart(2, "0");
    return s >= 3600 ? `${Math.floor(s / 3600)}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}` : `${p(Math.floor(s / 60))}:${p(s % 60)}`;
  }

  // ─── Calendrier ───

  const day = $derived(now.toDateString());
  const month = $derived.by(() => {
    const today = new Date(day);
    const first = new Date(today.getFullYear(), today.getMonth() + shift, 1);
    const lead = (first.getDay() + 6) % 7; // la semaine commence le lundi
    const count = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
    // Toujours six semaines : la hauteur du panneau ne change pas d'un mois à l'autre.
    const days = Array.from({ length: 42 }, (_, i) => {
      const d = new Date(first.getFullYear(), first.getMonth(), i - lead + 1);
      return { n: d.getDate(), out: i < lead || i >= lead + count, today: d.toDateString() === day };
    });
    return { title: first.toLocaleDateString("fr-FR", { month: "long", year: "numeric" }), days };
  });
  const full = $derived(now.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" }));
</script>

<svelte:window
  oncontextmenu={(e) => e.preventDefault()}
  onblur={() => (open = false)}
  onfocus={() => (open = true)}
  onkeydown={(e) => e.key === "Escape" && api.hideControl()}
/>

{#snippet range(icon: string, label: string, value: number, off: boolean, toggle: (() => void) | null, input: (v: number) => void)}
  <div class="slide" class:off>
    <button class="btn ghost icon" aria-label={label} title={label} disabled={!toggle} onclick={() => toggle?.()}><Icon name={icon} size={17} /></button>
    <input type="range" min="0" max="100" aria-label={label} {value} style:--p={`${value}%`} oninput={(e) => input(+e.currentTarget.value)} />
    <span class="num">{value}</span>
  </div>
{/snippet}

<div class="scroll">
  <div class="panel" bind:this={box}>
    <div class="tiles">
      {#if ctl && ctl.wifi !== null}
        <button class="tile" class:on={ctl.wifi} disabled={busy === "wifi"} onclick={() => toggleRadio("wifi")}>
          <Icon name="wifi" size={18} /><span><b>Wi-Fi</b><small>{ctl.wifi ? ctl.wifi_name || "Activé" : "Désactivé"}</small></span>
        </button>
      {/if}
      {#if ctl && ctl.bluetooth !== null}
        <button class="tile" class:on={ctl.bluetooth} disabled={busy === "bluetooth"} onclick={() => toggleRadio("bluetooth")}>
          <Icon name="bluetooth" size={18} /><span><b>Bluetooth</b><small>{ctl.bluetooth ? "Activé" : "Désactivé"}</small></span>
        </button>
      {/if}
    </div>

    {#if volume}
      {@render range(volume.muted ? "mute" : "volume", volume.muted ? "Rétablir le son" : "Couper le son", Math.round(volume.volume * 100), volume.muted, toggleMute, (v) => {
        volume = { ...volume!, volume: v / 100 };
        sendVolume(v / 100);
      })}
    {/if}
    {#if mic}
      {@render range(mic.muted ? "mic_off" : "mic", mic.muted ? "Rétablir le micro" : "Couper le micro", Math.round(mic.volume * 100), mic.muted, toggleMic, (v) => {
        mic = { ...mic!, volume: v / 100 };
        sendMic(v / 100);
      })}
    {/if}
    {#if ctl && ctl.brightness !== null}
      {@render range("sun", "Luminosité", ctl.brightness, false, null, (v) => {
        ctl = { ...ctl!, brightness: v };
        sendLight(v);
      })}
    {/if}

    {#if media}
      <div class="block media">
        {#if media.cover}<img src={media.cover} alt="" />{:else}<span class="nocover"><Icon name="speaker" size={18} /></span>{/if}
        <button class="what" title={`Ouvrir ${media.app}`} onclick={() => attempt(api.mediaFocus())}><b>{media.title}</b><small>{media.artist || media.app}</small></button>
        <button class="btn ghost icon" aria-label="Précédent" onclick={() => play("prev")}><Icon name="prev" size={16} /></button>
        <button class="btn ghost icon" aria-label="Lecture ou pause" onclick={() => play("toggle")}><Icon name={media.playing ? "pause" : "play"} size={18} /></button>
        <button class="btn ghost icon" aria-label="Suivant" onclick={() => play("next")}><Icon name="next" size={16} /></button>
      </div>
    {/if}

    <div class="block">
      <div class="calhead">
        <button class="today" title="Revenir à aujourd'hui" onclick={() => (shift = 0)}><b>{shift ? month.title : full}</b></button>
        <button class="btn ghost icon" aria-label="Mois précédent" onclick={() => shift--}><Icon name="up_small" size={16} /></button>
        <button class="btn ghost icon" aria-label="Mois suivant" onclick={() => shift++}><Icon name="down_small" size={16} /></button>
      </div>
      <div class="cal">
        {#each ["lu", "ma", "me", "je", "ve", "sa", "di"] as d}<span class="dow">{d}</span>{/each}
        {#each month.days as d}<span class:out={d.out} class:now={d.today}>{d.n}</span>{/each}
      </div>
    </div>

    <div class="block timer">
      <Icon name="clock" size={16} />
      {#if timer.done}
        <b class="grow">Minuteur terminé</b>
        <button class="btn primary" onclick={() => attempt(api.setTimer(0))}>Arrêter</button>
      {:else if timer.ends}
        <b class="grow big">{clock(left)}</b>
        <button class="btn" onclick={() => attempt(api.setTimer(0))}>Annuler</button>
      {:else}
        {#each [5, 10, 25] as m}<button class="chip" onclick={() => start(m)}>{m} min</button>{/each}
        <form onsubmit={(e) => { e.preventDefault(); start(parseFloat(minutes.replace(",", "."))); }}>
          <input class="field" bind:value={minutes} inputmode="decimal" placeholder="Minutes" aria-label="Durée en minutes" />
          <button class="btn icon" aria-label="Lancer le minuteur"><Icon name="play" size={14} /></button>
        </form>
      {/if}
    </div>

    {#if error}<div class="error">{error}</div>{/if}

    <footer>
      {#if battery?.present}
        <button class="btn ghost" title="Alimentation et batterie" onclick={() => run("uri:ms-settings:powersleep")}><Icon name="bolt" size={15} /> {battery.percent} %{battery.charging ? ", en charge" : ""}</button>
      {/if}
      <span class="grow"></span>
      <button class="btn ghost icon" title="Verrouiller" aria-label="Verrouiller" onclick={() => run("system:lock")}><Icon name="lock" size={16} /></button>
      <button class="btn ghost icon" title="Mettre en veille" aria-label="Mettre en veille" onclick={() => run("system:sleep")}><Icon name="moon" size={16} /></button>
      {#each [["system:restart", "refresh", "Redémarrer"], ["system:shutdown", "power", "Arrêter le PC"]] as [action, icon, label]}
        <button class="btn ghost" class:icon={confirming !== action} class:bad={confirming === action} title={label} aria-label={label} onclick={() => run(action, true)}>
          <Icon name={icon} size={16} />{#if confirming === action}{label} ?{/if}
        </button>
      {/each}
    </footer>
  </div>
</div>

<style>
  .scroll {
    height: 100%;
    overflow-y: auto;
    background: var(--window);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
  }
  .tiles {
    display: flex;
    gap: 8px;
  }
  .tile {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    height: 52px;
    padding: 0 12px;
    border: 1px solid var(--stroke);
    border-radius: 8px;
    background: var(--card);
    text-align: left;
  }
  .tile.on {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
  }
  .tile:disabled {
    opacity: 0.6;
  }
  .tile :global(svg) {
    flex: none;
  }
  .tile span,
  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.3;
  }
  .tile b,
  .tile small,
  .what b,
  .what small {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  b {
    font-size: 13px;
    font-weight: 600;
  }
  small {
    font-size: 11.5px;
    opacity: 0.75;
  }
  .slide {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .slide.off input {
    opacity: 0.45;
  }
  .slide .btn:disabled {
    opacity: 1;
  }
  .num {
    width: 26px;
    font-size: 12px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
  }
  .block {
    padding: 8px 10px;
    border: 1px solid var(--stroke);
    border-radius: 8px;
    background: var(--card);
  }
  .media,
  .timer,
  .calhead,
  form,
  footer {
    display: flex;
    align-items: center;
  }
  .media {
    gap: 4px;
  }
  .media img,
  .nocover {
    flex: none;
    width: 40px;
    height: 40px;
    margin-right: 6px;
    border-radius: 6px;
    object-fit: cover;
  }
  .nocover {
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .what,
  .today {
    flex: 1;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
  }
  .today b::first-letter {
    text-transform: uppercase;
  }
  .today b {
    display: block;
  }
  .cal {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    justify-items: center;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
  }
  .cal span {
    display: grid;
    place-items: center;
    width: 28px;
    height: 26px;
  }
  .cal .dow {
    font-size: 11px;
    color: var(--text-3);
  }
  .cal .out {
    color: var(--text-3);
  }
  .cal .now {
    width: 26px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 600;
  }
  .timer {
    gap: 8px;
    min-height: 50px;
  }
  .timer :global(svg) {
    flex: none;
  }
  .big {
    font-size: 18px;
    font-variant-numeric: tabular-nums;
  }
  form {
    flex: 1;
    justify-content: flex-end;
    gap: 6px;
  }
  .timer .chip {
    flex: none;
    padding: 0 8px;
    white-space: nowrap;
  }
  form .field {
    width: 72px;
    height: 32px;
    padding: 0 8px;
    font-size: 12.5px;
  }
  footer {
    gap: 2px;
  }
  footer .btn {
    padding: 0 8px;
    font-size: 12.5px;
  }
  .grow {
    flex: 1;
  }
  .bad,
  .error {
    color: var(--bad);
  }
  .error {
    font-size: 12.5px;
  }
</style>
