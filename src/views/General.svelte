<script lang="ts">
  import { onMount, tick } from "svelte";
  import { _ } from "svelte-i18n";
  import { Rocket, ListOrdered, Cpu, PackagePlus, History, Pin, Lock } from "lucide-svelte";
  import Card from "../components/Card.svelte";
  import Hint from "../components/Hint.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { api } from "../lib/api";
  import { boot, ensureState, loadState, loadStateAsAdmin, t, type Op, type Setting } from "../lib/boot";
  import { queue, unqueue, onReleased } from "../lib/pending";

  // loader.conf and the kernel command line. Only what was changed is written:
  // opening this page and applying never pins the boot to one kernel.
  let mode = "newest";
  let entry = "";
  let timeout = 0;
  let wait = false;
  let consoleMode = "";
  let editor = true;
  let autoEntries = true;
  let autoFirmware = true;
  let cmdline = "";
  let savedCmdline = "";
  let baseline: Record<string, string> | null = null;

  const yesNo = (value: boolean) => (value ? "yes" : "no");

  async function fill() {
    baseline = null;
    savedCmdline = cmdline = await api.invoke<string>("read_cmdline").catch(() => "");
    const state = $boot;
    const value = state.default;
    mode = value === "@saved" ? "last" : value === "" || value.endsWith("-*") ? "newest" : "fixed";
    entry = mode === "fixed" ? value : (state.entries[0]?.file ?? "");
    wait = state.timeout === "menu-force";
    timeout = Number.parseInt(state.timeout, 10) || 0;
    consoleMode = state.consoleMode;
    editor = state.editor !== "no";
    autoEntries = state.autoEntries !== "no";
    autoFirmware = state.autoFirmware !== "no";
    await tick();
    baseline = values;
  }

  onMount(() => {
    void ensureState().then(fill);
    return onReleased((keys) => {
      if (keys === "all" || keys.includes("general")) void loadState().then(fill);
    });
  });

  // The state can arrive after the page opens, once the password is given.
  let wasUnreadable = false;
  $: if ($boot.loaded) {
    if (wasUnreadable && !$boot.unreadable) void fill();
    wasUnreadable = $boot.unreadable;
  }

  $: seconds = Number.isFinite(timeout) ? Math.max(0, Math.trunc(timeout)) : 0;
  $: values = {
    default: mode === "last" ? "@saved" : mode === "newest" ? `${$boot.token}-*` : entry,
    timeout: wait ? "menu-force" : String(seconds),
    "console-mode": consoleMode,
    editor: yesNo(editor),
    "auto-entries": yesNo(autoEntries),
    "auto-firmware": yesNo(autoFirmware),
    cmdline,
  } as Record<string, string>;
  $: noRoot = !/(^|\s)root=\S/.test(cmdline);
  $: if (baseline && !$boot.unreadable) sync(values);

  function sync(now: Record<string, string>) {
    const settings: Setting[] = Object.entries(now)
      .filter(([key, value]) => key !== "cmdline" && value !== baseline?.[key])
      .map(([key, value]) => ({ key, value }));
    const ops: Op[] = settings.length > 0 ? [{ op: "save-loader", settings }] : [];
    // A command line without root= is never written.
    if (cmdline !== savedCmdline && !noRoot) ops.push({ op: "save-cmdline", cmdline });
    if (ops.length === 0) unqueue("general");
    else queue({ key: "general", label: t("pending.label.general"), ops });
  }

  $: modes = [
    { id: "fixed", icon: Pin, title: $_("general.modeFixed"), text: $_("general.modeFixedText") },
    { id: "newest", icon: PackagePlus, title: $_("general.modeNewest"), text: $_("general.modeNewestText") },
    { id: "last", icon: History, title: $_("general.modeLast"), text: $_("general.modeLastText") },
  ];

  const field = "bg-surface-2 border border-border rounded px-2 py-1.5 text-[0.85rem] text-text-bright outline-none focus-visible:ring-2 focus-visible:ring-primary/60 disabled:opacity-50";
</script>

{#if $boot.unreadable}
  <div class="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-surface-2/60 px-3 py-2.5">
    <Lock size={15} class="shrink-0 text-text-muted" />
    <p class="min-w-0 flex-1 text-[0.78rem] text-text">{$_("entries.unreadable")}</p>
    <button class="px-3 py-1.5 rounded bg-primary hover:bg-primary-hover text-text-bright text-[0.78rem] font-semibold" on:click={loadStateAsAdmin}>{$_("entries.read")}</button>
  </div>
{:else}
  <div class="grid gap-4 xl:grid-cols-2 items-start">
    <Card title={$_("general.boot")} subtitle={$_("general.bootSub")} icon={Rocket}>
      <div class="flex flex-col gap-4">
        <div>
          <p class="text-[0.82rem] font-medium text-text-bright mb-2">{$_("general.bootMode")}</p>
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5" role="radiogroup" aria-label={$_("general.bootMode")}>
            {#each modes as item (item.id)}
              <button
                type="button"
                role="radio"
                aria-checked={mode === item.id}
                class="text-left rounded-xl border p-3.5 transition-colors {mode === item.id ? 'border-primary bg-primary/10 ring-1 ring-primary/50' : 'border-border bg-surface-2/40 hover:bg-surface-2'}"
                on:click={() => (mode = item.id)}
              >
                <span class="flex items-center gap-2 text-[0.86rem] font-semibold {mode === item.id ? 'text-primary' : 'text-text-bright'}">
                  <svelte:component this={item.icon} size={16} />
                  {item.title}
                </span>
                <span class="block mt-1.5 text-[0.74rem] leading-snug text-text-muted">{item.text}</span>
              </button>
            {/each}
          </div>
        </div>
        {#if mode === "fixed"}
          <div>
            <label for="boot-entry" class="block text-[0.82rem] font-medium text-text-bright mb-1.5">{$_("general.bootEntry")}</label>
            <select id="boot-entry" class="{field} w-full" bind:value={entry}>
              {#if entry && !$boot.entries.some((item) => item.file === entry)}<option value={entry}>[{entry}]</option>{/if}
              {#each $boot.entries as item (item.file)}
                <option value={item.file}>{item.title} {item.version}</option>
              {/each}
            </select>
            <Hint text={$_("hints.bootEntry")} />
          </div>
        {/if}
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <label for="boot-timeout" class="block text-[0.82rem] font-medium text-text-bright mb-1.5">{$_("general.timeout")}</label>
            <input id="boot-timeout" type="number" min="0" max="999" class="{field} w-full" disabled={wait} bind:value={timeout} />
            <Hint text={$_("hints.timeout")} />
          </div>
          <div>
            <label for="console-mode" class="block text-[0.82rem] font-medium text-text-bright mb-1.5">{$_("general.consoleMode")}</label>
            <select id="console-mode" class="{field} w-full" bind:value={consoleMode}>
              <option value="">{$_("general.default")}</option>
              {#each ["auto", "max", "keep", "0", "1", "2"] as value}<option {value}>{value}</option>{/each}
            </select>
            <Hint text={$_("hints.consoleMode")} />
          </div>
        </div>
        <Toggle label={$_("general.wait")} bind:checked={wait} />
      </div>
    </Card>

    <div class="flex flex-col gap-4">
      <Card title={$_("general.menu")} subtitle={$_("general.menuSub")} icon={ListOrdered}>
        <div class="flex flex-col gap-3.5">
          <div>
            <Toggle label={$_("general.otherOses")} bind:checked={autoEntries} />
            <Hint text={$_("hints.otherOses")} />
          </div>
          <div>
            <Toggle label={$_("general.firmware")} bind:checked={autoFirmware} />
            <Hint text={$_("hints.firmware")} />
          </div>
          <div>
            <Toggle label={$_("general.editor")} bind:checked={editor} />
            <Hint text={$_("hints.editor")} />
          </div>
        </div>
      </Card>

      <Card title={$_("general.kernelParams")} subtitle={$_("general.kernelParamsSub")} icon={Cpu}>
        <input type="text" class="{field} w-full font-mono" placeholder="root=UUID=... quiet splash" bind:value={cmdline} maxlength="4000" />
        {#if noRoot && cmdline !== savedCmdline}
          <p class="mt-2 text-[0.76rem] text-warning" role="alert">{$_("general.noRoot")}</p>
        {/if}
        <Hint text={$_("hints.kernelParams")} />
      </Card>
    </div>
  </div>
{/if}
