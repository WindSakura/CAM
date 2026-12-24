import { spawnSync } from 'node:child_process';
import { readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const task = process.argv[2];
const tasks = new Set(['wasmJsBrowserDevelopmentRun', 'wasmJsBrowserDistribution']);
if (!tasks.has(task)) throw new Error(`Unsupported Gradle task: ${task}`);

if (task === 'wasmJsBrowserDistribution' && process.env.CAM_SKIP_UI_BUILD === '1') {
  const output = new URL('../build/dist/wasmJs/productionExecutable/', import.meta.url);
  const hasIndex = statSync(new URL('index.html', output), { throwIfNoEntry: false })?.isFile();
  const entries = hasIndex ? readdirSync(output, { withFileTypes: true }) : [];
  if (entries.some((entry) => entry.isFile() && entry.name.endsWith('.wasm')) &&
      entries.some((entry) => entry.isFile() && entry.name.endsWith('.js'))) {
    console.log('Reusing the WasmJs production distribution.');
    process.exit(0);
  }
  throw new Error('CAM_SKIP_UI_BUILD=1 requires a complete WasmJs production distribution.');
}

const windows = process.platform === 'win32';
const wrapper = windows ? '.\\gradlew.bat' : './gradlew';
const args = [wrapper, task, '--console=plain'];
const { status, error } = spawnSync(windows ? 'cmd.exe' : 'sh', windows ? ['/d', '/c', ...args] : args, {
  cwd: fileURLToPath(new URL('..', import.meta.url)),
  stdio: 'inherit',
});
if (error) throw error;
process.exitCode = status ?? 1;
