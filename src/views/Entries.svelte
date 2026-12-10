<script lang="ts">
  import { onMount } from "svelte";
  import { _ } from "svelte-i18n";
  import { Lock, Plus, Trash2 } from "lucide-svelte";
  import Card from "../components/Card.svelte";
  import Hint from "../components/Hint.svelte";
  import { boot, ensureState, loadState, loadStateAsAdmin, t } from "../lib/boot";
  import { pending, queue, unqueue, onReleased } from "../lib/pending";

  // The entry files of the boot partition. Only the ones added here can be
  // removed: the rest follow the installed kernels.
  const TEMPLATE = "title My system\nefi /EFI/name/loader.efi";

  let adding = false;
  let text = TEMPLATE;
  let error = "";

  onMount(() => {
    void ensureState();
    return onReleased((keys) => {
      if (keys === "all") void loadState();
    });
  });

  function add() {
    const lines = text.split("\n").map((line) => line.trim()).filter((line) => line && !line.startsWith("#"));
    const title = lines.map((line) => /^title\s+(.+)$/.exec(line)?.[1]).find(Boolean);
    if (!title || !lines.some((line) => /^(linux|efi)\s+\//.test(line))) {
      error = t("entries.invalid");
      return;
    }
    if ($boot.entries.some((entry) => entry.title === title)) {
      error = t("entries.duplicate");
      return;
    }
    queue({ key: `add:${title}`, label: t("pending.label.addEntry", { name: title }), ops: [{ op: "add-entry", text }] });
    adding = false;
    text = TEMPLATE;
    error = "";
  }

  function toggleRemoval(file: string, title: string, queued: boolean) {
    if (queued) unqueue(`remove:${file}`);
    else queue({ key: `remove:${file}`, label: t("pending.label.removeEntry", { name: title }), ops: [{ op: "remove-entry", file }] });
  }

  $: added = $pending.filter((item) => item.key.startsWith("add:"));
  $: removed = new Set($pending.filter((item) => item.key.startsWith("remove:")).map((item) => item.key.slice(7)));
  // The entry that starts by default, when loader.conf says which one it is.
  $: starts = $boot.default.endsWith("-*") ? $boot.entries.find((e) => e.file.startsWith($boot.default.slice(0, -1)))?.file : $boot.default;
  const button = "flex items-center gap-1.5 px-3 py-2 rounded-lg text-[0.8rem] font-semibold";
</script>

<div class="flex flex-col gap-2.5">
  {#if $boot.unreadable}
    <div class="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-surface-2/60 px-3 py-2.5">
      <Lock size={15} class="shrink-0 text-text-muted" />
      <p class="min-w-0 flex-1 text-[0.78rem] text-text">{$_("entries.unreadable")}</p>
      <button class="{button} bg-primary hover:bg-primary-hover text-text-bright" on:click={loadStateAsAdmin}>{$_("entries.read")}</button>
    </div>
  {:else if $boot.loaded && $boot.entries.length === 0}
    <p class="text-[0.82rem] text-text-muted">{$_("entries.empty")}</p>
  {/if}

  {#each $boot.entries as entry (entry.file)}
    <div class="flex items-center gap-3 rounded-xl border border-border bg-surface px-4 py-3">
      <div class="min-w-0 flex-1">
        <p class="text-[0.86rem] font-semibold text-text-bright break-words {removed.has(entry.file) ? 'line-through opacity-60' : ''}">{entry.title} {entry.version}</p>
        <p class="font-mono text-[0.7rem] text-text-muted break-all">{entry.file}</p>
        {#if entry.path}<p class="font-mono text-[0.7rem] text-text-muted break-all">{entry.path}</p>{/if}
      </div>
      {#if entry.file === starts}
        <span class="rounded-full bg-primary/15 text-primary px-2.5 py-0.5 text-[0.68rem]">{$_("entries.byDefault")}</span>
      {/if}
      {#if entry.custom}
        <button class="{button} border border-border text-text hover:bg-surface-2" title={$_("common.remove")} aria-label={$_("common.remove")} aria-pressed={removed.has(entry.file)} on:click={() => toggleRemoval(entry.file, entry.title, removed.has(entry.file))}>
          <Trash2 size={14} />
        </button>
      {/if}
    </div>
  {/each}

  {#each added as item (item.key)}
    <div class="rounded-xl border border-dashed border-primary px-4 py-3 text-[0.82rem] text-text">{item.label}</div>
  {/each}

  {#if adding}
    <Card title={$_("entries.add")} subtitle={$_("entries.addSub")} icon={Plus}>
      <textarea class="w-full h-32 bg-surface-2 border border-border rounded px-2 py-1.5 font-mono text-[0.8rem] text-text-bright outline-none focus-visible:ring-2 focus-visible:ring-primary/60" spellcheck="false" bind:value={text}></textarea>
      {#if error}<p class="mt-1 text-[0.76rem] text-warning" role="alert">{error}</p>{/if}
      <Hint text={$_("hints.addEntry")} />
      <div class="mt-3 flex justify-end gap-2">
        <button class="{button} border border-border text-text hover:bg-surface-2" on:click={() => (adding = false)}>{$_("common.cancel")}</button>
        <button class="{button} bg-primary hover:bg-primary-hover text-text-bright" on:click={add}>{$_("pending.stage")}</button>
      </div>
    </Card>
  {:else if !$boot.unreadable}
    <div><button class="{button} bg-primary hover:bg-primary-hover text-text-bright" on:click={() => (adding = true)}><Plus size={15} />{$_("entries.add")}</button></div>
  {/if}
</div>
