<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Shell from "./Shell.svelte";
  import Palette from "./Palette.svelte";
  import Picker from "./Picker.svelte";
  import Widget from "./Widget.svelte";
  import Tip from "./Tip.svelte";
  import Dock from "./Dock.svelte";
  import DockMenu from "./DockMenu.svelte";
  import StartMenu from "./StartMenu.svelte";

  // Une seule application Svelte pour toutes les fenêtres : on regarde laquelle nous héberge.
  const label = getCurrentWindow().label;
  const isPalette = location.hash === "#palette" || label === "palette";
  const isPicker = location.hash === "#picker" || label === "picker";
  const isWidget = location.hash === "#widget" || label === "widget";
  const isDock = location.hash === "#dock" || label === "dock";
  const isDockMenu = location.hash === "#dockmenu" || label === "dockmenu";
  const isStart = location.hash === "#start" || label === "start";
  const isTip = location.hash === "#tip" || label === "tip";
</script>

{#if isTip}
  <Tip />
{:else if isDock}
  <Dock />
{:else if isDockMenu}
  <DockMenu />
{:else if isStart}
  <StartMenu />
{:else if isWidget}
  <Widget />
{:else if isPicker}
  <Picker />
{:else if isPalette}
  <Palette />
{:else}
  <Shell />
{/if}
