// What the system says about the processes of a run.
//
// Never waited for in place: the network of the test goes through the process
// this runs in, and would stand still for as long.

import { execFile } from 'node:child_process';
import { readdirSync, readlinkSync } from 'node:fs';
import { promisify } from 'node:util';

const run = async (command, ...parts) =>
  (await promisify(execFile)(command, parts, { maxBuffer: 64 * 1024 * 1024, windowsHide: true })).stdout;

const powershell = (script) => run('powershell', '-NoProfile', '-Command', script);

/// Every process there is: its number, its parent's, its megabytes and its
/// command line.
async function everyProcess() {
  if (process.platform === 'win32') {
    const all = JSON.parse(await powershell(
      'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,WorkingSetSize,Name,CommandLine | ConvertTo-Json -Compress'));
    return all.map((one) => ({
      pid: one.ProcessId,
      parent: one.ParentProcessId,
      megabytes: Math.round(one.WorkingSetSize / 1048576),
      command: one.CommandLine ?? one.Name,
    }));
  }
  const all = await run('ps', '-axo', 'pid=,ppid=,rss=,stat=,command=');
  return all.split('\n').flatMap((line) => {
    const [, pid, parent, kilobytes, state, command] = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/.exec(line) ?? [];
    // One that has ended and that nobody has looked after yet is no process.
    if (!pid || state.startsWith('Z')) return [];
    return [{ pid: Number(pid), parent: Number(parent), megabytes: Math.round(kilobytes / 1024), command }];
  });
}

/// How many processes a program has begun and not ended: its helper, and those
/// of its web views. On a Mac the system starts the latter, and which program
/// they are for it does not say, so all there are count.
export async function processesOf(pid) {
  const all = await everyProcess();
  const found = new Set([pid]);
  for (let before = 0; before !== found.size;) {
    before = found.size;
    all.filter(({ parent }) => found.has(parent)).forEach((child) => found.add(child.pid));
  }
  const elsewhere = process.platform === 'darwin'
    ? all.filter((one) => !found.has(one.pid) && one.command.includes('com.apple.WebKit.')).length : 0;
  return found.size - 1 + elsewhere;
}

/// The process a program serves the network with, if there is one.
export async function helperOf(pid) {
  return (await everyProcess())
    .find(({ parent, command }) => parent === pid && command.includes('--remote-console'))?.pid ?? null;
}

/// How much memory a process holds, in megabytes.
export async function memoryOf(pid) {
  return (await everyProcess()).find((one) => one.pid === pid)?.megabytes ?? null;
}

/// How many sockets a process holds.
export async function socketsOf(pid) {
  if (process.platform === 'win32') {
    return Number(await powershell(
      `@(Get-NetTCPConnection -OwningProcess ${pid} -ErrorAction SilentlyContinue | Where-Object State -ne TimeWait).Count`));
  }
  if (process.platform === 'darwin') {
    return (await run('lsof', '-nP', '-a', '-i', '-p', String(pid)).catch(() => '')).split('\n').length - 2;
  }
  return readdirSync(`/proc/${pid}/fd`).filter((fd) => {
    try {
      return readlinkSync(`/proc/${pid}/fd/${fd}`).startsWith('socket:');
    } catch {
      return false;
    }
  }).length;
}
