import { get, writable } from "svelte/store";
import { _ } from "svelte-i18n";
import { save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { runJobDetailed } from "./job";
import { askBackupDialog } from "./dialogs";

// The window never writes a file of the boot loader: every change is a list of
// named operations that the privileged helper validates and runs (see
// src-tauri/src/commands/privileged.rs). This file holds their shape, the
// reading commands and the optional copy offered before the first change.
// The changes themselves are collected and applied together in pending.ts.

export interface Setting {
  key: string;
  value: string;
}

export type Op =
  | { op: "save-loader"; settings: Setting[] }
  | { op: "save-cmdline"; cmdline: string }
  | { op: "add-entry"; text: string }
  | { op: "remove-entry"; file: string }
  | { op: "read-boot" };

export interface Entry {
  file: string;
  title: string;
  version: string;
  path: string;
  custom: boolean;
  kernel: boolean;
}

export interface BootState {
  loaded: boolean;
  unreadable: boolean;
  token: string;
  default: string;
  timeout: string;
  consoleMode: string;
  editor: string;
  autoEntries: string;
  autoFirmware: string;
  entries: Entry[];
}

export const t = (key: string, values?: Record<string, string | number>) => get(_)(key, { values });

export interface OpsResult {
  ok: boolean;
  output: string;
}

/** Runs the operations as administrator in one go (one password). */
export async function runOps(ops: Op[], onOutput?: (output: string) => void): Promise<OpsResult> {
  try {
    const status = await runJobDetailed("run_privileged_ops", { ops }, onOutput);
    return { ok: status.success, output: status.output };
  } catch (error) {
    return { ok: false, output: String(error) };
  }
}

const EMPTY: BootState = { loaded: false, unreadable: false, token: "", default: "", timeout: "", consoleMode: "", editor: "", autoEntries: "", autoFirmware: "", entries: [] };

// The boot partition is usually open only to root. Once it has been read as
// administrator, what was read is kept for the session.
export const boot = writable<BootState>(EMPTY);
let dump: string | undefined;

/** Keeps what a read-boot operation printed. */
export function takeStateFrom(output: string): void {
  const lines = output.split("\n").filter((line) => line.startsWith("@@loader ") || line.startsWith("@@entry "));
  if (lines.length > 0) dump = lines.join("\n");
}

export async function loadState(): Promise<BootState> {
  try {
    let state = await api.invoke<BootState>("get_boot_state", {});
    if (state.unreadable && dump !== undefined) state = await api.invoke<BootState>("get_boot_state", { dump });
    boot.set({ ...state, loaded: true });
  } catch (error) {
    console.error("Reading the boot partition failed", error);
    boot.set({ ...EMPTY, loaded: true });
  }
  return get(boot);
}

export async function loadStateAsAdmin(): Promise<void> {
  const result = await runOps([{ op: "read-boot" }]);
  if (!result.ok) return;
  takeStateFrom(result.output);
  await loadState();
}

let first: Promise<void> | null = null;

/** The first read of the session; asks for the password at once if it is needed. */
export function ensureState(): Promise<void> {
  first ??= loadState().then((state) => (state.unreadable ? loadStateAsAdmin() : undefined));
  return first;
}

// A copy of the settings is offered before the first change of a session,
// saved where the user chooses so nothing piles up beside the originals.
let backupDecided = false;

async function saveBackup(): Promise<{ ok: boolean; error?: string }> {
  const day = new Date().toISOString().slice(0, 10).replaceAll("-", "");
  const path = await save({ title: t("backup.saveTitle"), defaultPath: `systemd-boot-backup-${day}.txt` });
  if (!path) return { ok: false };
  try {
    await api.invoke("save_boot_backup", { path, dump });
    return { ok: true };
  } catch (error) {
    return { ok: false, error: String(error) };
  }
}

/** True when the change can go on. */
export async function askBackup(): Promise<boolean> {
  if (backupDecided) return true;
  const proceed = await askBackupDialog(t("backup.title"), t("backup.body"), saveBackup);
  if (proceed) backupDecided = true;
  return proceed;
}
