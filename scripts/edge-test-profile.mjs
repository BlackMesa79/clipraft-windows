import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, rm } from 'node:fs/promises';
import path from 'node:path';

export const edgeExecutable = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';

/** @returns {Promise<{ path: string, remove: () => Promise<void> }>} */
export async function createEdgeProfile() {
  const profileRoot = path.resolve('.tools/edge-test-profiles');
  await mkdir(profileRoot, { recursive: true });
  const profilePath = await mkdtemp(path.join(profileRoot, 'profile-'));
  return {
    path: profilePath,
    // Edge 的子进程在 Windows 上可能比主进程稍晚释放文件句柄。
    remove: () =>
      rm(profilePath, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }),
  };
}

/** @returns {Promise<{ profile: string, close: () => Promise<void> }>} */
export async function launchHeadlessEdge() {
  const profile = await createEdgeProfile();
  const browser = spawn(
    edgeExecutable,
    [
      '--headless=new',
      '--disable-gpu',
      '--no-first-run',
      '--no-default-browser-check',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile.path}`,
      'about:blank',
    ],
    { windowsHide: true, stdio: 'ignore' },
  );
  const closed = new Promise((resolve) => browser.once('close', resolve));
  try {
    await once(browser, 'spawn');
  } catch (error) {
    await closed;
    await profile.remove();
    throw error;
  }

  return {
    profile: profile.path,
    async close() {
      if (browser.exitCode === null && browser.signalCode === null) browser.kill();
      await closed;
      await profile.remove();
    },
  };
}
