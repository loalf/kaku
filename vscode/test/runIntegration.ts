// Runs the integration tests in a downloaded VS Code, against a kaku build:
// KAKU_PATH, else ../target/release/kaku, else `kaku` on PATH.
import * as fs from 'node:fs';
import * as path from 'node:path';
import { downloadAndUnzipVSCode, runTests } from '@vscode/test-electron';

async function main(): Promise<void> {
  const root = path.resolve(__dirname, '..', '..');
  const built = path.resolve(root, '..', 'target', 'release', 'kaku');
  const kaku = process.env.KAKU_PATH || (fs.existsSync(built) ? built : 'kaku');
  let vscodeExecutablePath = await downloadAndUnzipVSCode();
  // Recent macOS builds name the executable `Code`, not `Electron`.
  const renamed = path.join(path.dirname(vscodeExecutablePath), 'Code');
  if (!fs.existsSync(vscodeExecutablePath) && fs.existsSync(renamed)) {
    vscodeExecutablePath = renamed;
  }
  await runTests({
    vscodeExecutablePath,
    extensionDevelopmentPath: root,
    extensionTestsPath: path.join(__dirname, 'integration', 'index'),
    launchArgs: [path.join(root, 'test', 'fixtures'), '--disable-extensions', '--disable-workspace-trust'],
    extensionTestsEnv: { KAKU_PATH: kaku },
  });
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
