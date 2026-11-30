// Processes a cloud agent starts and leaves running: a dev server it then queries with curl, a
// watcher, a build too long to wait on. Without them an agent could not start a server and test it
// (shell waits for a command to exit, and stops a server at the timeout). The shape follows the two
// harnesses models are trained in: Codex's exec_command returns a session id when a command is
// still running after its yield time (10 s) and write_stdin polls it; Claude Code's Bash has
// run_in_background, with tools to read the output and kill the shell.
//
// Each process is spawned exactly as shell spawns one (same sandbox wrap, same scrubbed
// environment), after the same approval: the call that starts it is an ordinary shell call. Every
// one is killed when the task ends, so nothing an agent started outlives its run.
import { spawn, type ChildProcess } from "node:child_process";
import { wrap } from "../sandbox.ts";
import { childEnv, killTree } from "./tools.ts";

const MAX_RUNNING = 4; // per agent; a fifth is refused until one is stopped
const BUFFER_CHARS = 200_000; // unread output kept per process; older text is dropped first
const READ_CHARS = 16_000; // one read's share: the newest text when more is waiting
export const LIFETIME_MS = 30 * 60_000; // a forgotten process is stopped after this

interface Proc {
  id: string;
  label: string; // the command, for listings
  child: ChildProcess;
  unread: string;
  dropped: number; // characters lost from `unread` because nobody read them in time
  exit?: number;
  timer: ReturnType<typeof setTimeout>;
}

export class Background {
  private procs = new Map<string, Proc>();
  private next = 1;

  get running(): number {
    return [...this.procs.values()].filter((p) => p.exit === undefined).length;
  }

  // Starts it and waits up to `yieldMs` for first output, or for it to exit if it is quick.
  async start(root: string, command: string, args: string[], label: string, opts: { sandbox?: boolean; network?: boolean; yieldMs?: number } = {}): Promise<string> {
    if (this.running >= MAX_RUNNING) {
      return `error: ${MAX_RUNNING} background processes are already running (${this.list()}). Stop one with shell_kill first.`;
    }
    const argv = opts.sandbox ? wrap(root, command, args, opts.network !== false) : { command, args };
    const child = spawn(argv.command, argv.args, { cwd: root, stdio: ["ignore", "pipe", "pipe"], env: childEnv() });
    const id = `bg${this.next++}`;
    const proc: Proc = { id, label, child, unread: "", dropped: 0, timer: setTimeout(() => this.kill(id), LIFETIME_MS) };
    proc.timer.unref?.();
    const add = (d: unknown) => {
      proc.unread += String(d);
      if (proc.unread.length > BUFFER_CHARS) {
        proc.dropped += proc.unread.length - BUFFER_CHARS;
        proc.unread = proc.unread.slice(-BUFFER_CHARS);
      }
    };
    child.stdout?.on("data", add);
    child.stderr?.on("data", add);
    child.on("exit", (code) => {
      proc.exit = code ?? -1;
      clearTimeout(proc.timer);
    });
    child.on("error", (err) => {
      add(`${err}\n`);
      proc.exit = -1;
    });
    this.procs.set(id, proc);
    await this.settle(proc, opts.yieldMs ?? 3_000);
    return `${proc.exit === undefined ? `started ${id}, still running` : `${id} exited with ${proc.exit}`}\n${this.drain(proc)}${proc.exit === undefined ? `\n[read more with shell_output("${id}"), stop it with shell_kill("${id}"); niti stops it when the task ends]` : ""}`;
  }

  // New output since the last read, waiting up to `waitMs` for some when there is none yet.
  async read(id: string, waitMs = 2_000): Promise<string> {
    const proc = this.procs.get(id);
    if (!proc) return `error: no background process ${id}${this.procs.size ? ` (yours: ${this.list()})` : ""}`;
    if (!proc.unread && proc.exit === undefined) await this.settle(proc, Math.min(Math.max(waitMs, 0), 30_000));
    const status = proc.exit === undefined ? "running" : `exited with ${proc.exit}`;
    const text = this.drain(proc);
    return `${id} ${status}\n${text || "(no new output)"}`;
  }

  kill(id: string): string {
    const proc = this.procs.get(id);
    if (!proc) return `error: no background process ${id}`;
    clearTimeout(proc.timer);
    if (proc.exit === undefined) {
      killTree(proc.child.pid);
      proc.child.kill("SIGKILL");
      proc.exit = -1;
    }
    const last = this.drain(proc);
    this.procs.delete(id);
    return `stopped ${id}${last ? `; its last output:\n${last}` : ""}`;
  }

  killAll(): void {
    for (const id of [...this.procs.keys()]) this.kill(id);
  }

  list(): string {
    return [...this.procs.values()].map((p) => `${p.id}: ${p.label.slice(0, 60)}${p.exit === undefined ? "" : ` (exited ${p.exit})`}`).join(", ");
  }

  private drain(proc: Proc): string {
    let text = proc.unread;
    let note = proc.dropped ? `[${proc.dropped} earlier characters were dropped unread]\n` : "";
    if (text.length > READ_CHARS) {
      note += `[${text.length - READ_CHARS} characters skipped; this is the newest output]\n`;
      text = text.slice(-READ_CHARS);
    }
    proc.unread = "";
    proc.dropped = 0;
    return note + text;
  }

  // Resolves when output arrives, the process exits, or `ms` passes.
  private settle(proc: Proc, ms: number): Promise<void> {
    return new Promise((res) => {
      if (proc.exit !== undefined) return res();
      const done = () => {
        clearTimeout(t);
        proc.child.stdout?.off("data", early);
        proc.child.off("exit", done);
        res();
      };
      // First output ends the wait early only after a short grace, so a server's banner arrives whole.
      const early = () => setTimeout(done, 300);
      const t = setTimeout(done, ms);
      proc.child.stdout?.once("data", early);
      proc.child.once("exit", done);
    });
  }
}
