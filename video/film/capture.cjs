// Captures the film's footage of real software, as pictures:
//   footage/vs-*.jpg     VS Code with the kaku extension (1360x765, at 2x or 3x)
//   footage/drag-*.jpg   each step of dragging the brand colour, in order
//   footage/page-*.jpg   the sign-in page Claude built, in Chrome
//   footage/marks.json   where things are in them, for the pointer and the camera
// VS Code opens in a window of its own with a temporary profile.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const ROOT = path.resolve(__dirname, '../..');
const { chromium, _electron } = require(path.join(ROOT, 'html2kaku/node_modules/playwright-core'));
const OUT = path.join(__dirname, 'footage');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const marks = {};

async function code() {
  const work = path.join(fs.mkdtempSync('/tmp/kf-'), 'habits');
  fs.mkdirSync(work);
  fs.copyFileSync(path.join(ROOT, 'video/demo/after.kaku'), path.join(work, 'habits.kaku'));
  const profile = fs.mkdtempSync('/tmp/kv-');
  fs.mkdirSync(`${profile}/u/User`, { recursive: true });
  const installed = path.join(os.homedir(), '.vscode/extensions');
  const ext = fs.readdirSync(installed).filter((n) => n.startsWith('loalf.kaku-lang-')).sort().at(-1);
  fs.cpSync(path.join(installed, ext), `${profile}/e/${ext}`, { recursive: true });
  fs.writeFileSync(`${profile}/u/User/settings.json`, JSON.stringify({
    'workbench.colorTheme': 'Default Light Modern', 'window.autoDetectColorScheme': false, 'workbench.startupEditor': 'none',
    'telemetry.telemetryLevel': 'off', 'update.mode': 'none', 'chat.disableAIFeatures': true, 'window.commandCenter': false,
    'workbench.secondarySideBar.defaultVisibility': 'hidden', 'workbench.layoutControl.enabled': false, 'git.enabled': false,
    'security.workspace.trust.enabled': false, 'workbench.tips.enabled': false, 'breadcrumbs.enabled': false,
  }));
  const bin = '/Applications/Visual Studio Code.app/Contents/MacOS/';
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(VSCODE|ELECTRON)/.test(k)));
  const app = await _electron.launch({
    executablePath: bin + (fs.existsSync(`${bin}Code`) ? 'Code' : 'Electron'), env, timeout: 40000,
    args: [`--user-data-dir=${profile}/u`, `--extensions-dir=${profile}/e`, '--disable-workspace-trust', '--skip-welcome', '--force-color-profile=srgb', work],
  });
  const proc = app.process();
  try {
    const page = await app.firstWindow();
    await sleep(4000);
    await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].setBounds({ x: 0, y: 30, width: 1360, height: 765 }));
    await sleep(800);
    const cdp = await page.context().newCDPSession(page);
    const shot = async (name, scale = 2) => {
      const r = await cdp.send('Page.captureScreenshot', { format: 'jpeg', quality: 94, clip: { x: 0, y: 0, width: 1360, height: 765, scale } });
      fs.writeFileSync(path.join(OUT, `${name}.jpg`), Buffer.from(r.data, 'base64'));
    };
    await page.getByRole('treeitem', { name: /habits.kaku/ }).first().dblclick();
    let view;
    for (let i = 0; i < 80 && !view; i++) {
      await sleep(250);
      for (const f of page.frames()) if (await f.locator('#stage').count().catch(() => 0)) view = f;
    }
    if (!view) throw new Error('the preview did not open');
    await sleep(2500);
    const choose = async (re) => {
      const all = await view.locator('#target option').allTextContents();
      await view.locator('#target').selectOption({ label: all.find((t) => re.test(t)) });
      await sleep(1300);
    };
    const box = async (name, l) => { const b = await l.boundingBox(); marks[name] = [b.x, b.y, b.width, b.height].map((n) => Math.round(n * 10) / 10); return b; };
    const away = async () => { await page.mouse.move(500, 757); await sleep(500); };

    await page.keyboard.press('Meta+b');
    await choose(/Last week/);
    await away();
    await box('tokens', view.locator('#tokens'));
    await shot('vs-week', 3);
    await view.click('#tokens');
    await sleep(900);
    await away();
    await shot('vs-drawer', 3);
    await box('drawer', view.locator('#tokens-drawer'));
    const row = view.locator('#tokens-drawer').getByText('brand').first();
    await box('brand', row);
    await row.click();
    await sleep(900);
    await away();
    await shot('vs-picker', 2);
    const hue = await box('hue', view.locator('.hue'));
    const sv = await box('sv', view.locator('.sv'));

    // The drag, in one take: the hue, then the shade.
    marks.drag = [];
    let n = 0;
    const ease = (k) => (k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2);
    const drag = async (from, to, steps) => {
      await page.mouse.move(...from);
      await page.mouse.down();
      for (let i = 0; i <= steps; i++) {
        const k = ease(i / steps);
        const at = [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k];
        await page.mouse.move(...at);
        await sleep(140); // the drawing has followed
        await shot(`drag-${String(n++).padStart(3, '0')}`);
        marks.drag.push(at.map((x) => Math.round(x * 10) / 10));
      }
    };
    const knob = async (sel) => { const b = await view.locator(sel).boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
    await drag(await knob('.hue-knob'), [hue.x + hue.width * 0.675, hue.y + 5], 75);
    await page.mouse.up();
    marks.shade = n;
    await sleep(8000); // "Changed color.brand" goes away
    await drag(await knob('.sv-knob'), [sv.x + sv.width * 0.7, sv.y + sv.height * 0.12], 45);
    await page.mouse.up();
    await sleep(8000);
    await away();
    marks.colour = await view.locator('.color-fields .field-input').first().inputValue();

    await view.locator('.dialog-close').click();
    await view.click('#tokens');
    await choose(/^\s*App\s*$/);
    await away();
    await sleep(1500);
    await box('play', view.locator('#play'));
    await shot('vs-app', 3);
    await view.click('#play');
    await sleep(600);
    const flow = view.locator('#menus').getByText('Sign in', { exact: true }).first();
    await box('flow', flow);
    await shot('vs-menu', 3);
    await flow.click();
    await sleep(1000);
    await away();
    const screen = await box('screen', view.locator('#play-view > *').first());
    const k = screen.width / 390;
    await sleep(500);
    await shot('vs-welcome', 3);
    await page.mouse.move(screen.x + 195 * k, screen.y + 718 * k);
    await sleep(400);
    await shot('vs-welcome-over', 3);
    await page.mouse.click(screen.x + 195 * k, screen.y + 718 * k);
    await away();
    await sleep(4500);
    await box('when', view.locator('#play-whens button').first());
    await shot('vs-sign-in', 3);
    await view.locator('#play-whens button').first().click();
    await away();
    await sleep(4500);
    await shot('vs-wrong', 3);
  } finally {
    proc.kill('SIGKILL');
    await sleep(800);
    fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
    fs.rmSync(path.dirname(work), { recursive: true, force: true });
  }
}

async function site() {
  // page/ is what Claude built from the indigo drawing, unchanged.
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  const page = await (await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 3 })).newPage();
  const shot = (name) => page.screenshot({ path: path.join(OUT, `${name}.jpg`), type: 'jpeg', quality: 95, caret: 'initial' });
  await page.goto(`file://${__dirname}/page/sign-in.html`);
  await page.fill('#email', 'ana@example.com');
  await page.fill('#password', '0123456789');
  await page.evaluate(() => document.activeElement.blur());
  await page.waitForTimeout(400);
  await shot('page-filled');
  await page.fill('#password', '');
  await page.evaluate(() => document.activeElement.blur());
  await shot('page-00');
  await page.click('#password');
  for (let i = 1; i <= 10; i++) {
    await page.keyboard.type('x');
    await shot(`page-${String(i).padStart(2, '0')}`);
  }
  for (const [name, sel] of [['password', '#password'], ['submit', '#submit']]) {
    const b = await page.locator(sel).boundingBox();
    marks[`page-${name}`] = [b.x, b.y, b.width, b.height];
  }
  await page.click('#submit');
  for (let i = 0; i < 6; i++) await shot(`page-busy-${i}`);
  await page.waitForTimeout(1600);
  await shot('page-wrong');
  await browser.close();
}

// The end of the recorded session, as a terminal draws it: from 37 s on, 30
// pictures a second, without the prompt box and the status lines under it.
async function terminal() {
  const s = JSON.parse(fs.readFileSync(path.join(__dirname, 'session/session.json')));
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1200 }, deviceScaleFactor: 1 })).newPage();
  await page.setContent('<body style="margin:0;background:#17171C"><div id=t></div>');
  await page.addStyleTag({ path: path.join(__dirname, 'lib/xterm.css') });
  await page.addStyleTag({ content: '.xterm-cursor,.xterm-scrollable-element>.scrollbar{display:none!important}' });
  await page.addScriptTag({ path: path.join(__dirname, 'lib/xterm.js') });
  await page.evaluate(({ cols, rows }) => {
    window.term = new Terminal({ cols, rows, fontSize: 26, lineHeight: 1.2, fontFamily: 'Menlo', scrollback: 5000, theme: { background: '#17171C', foreground: '#EDE7DB' } });
    term.open(document.getElementById('t'));
  }, s);
  const write = (d) => page.evaluate((d) => new Promise((r) => term.write(d, () => requestAnimationFrame(() => requestAnimationFrame(r)))), d);
  const FROM = 37;
  let i = 0;
  for (let n = 0; n < 300; n++) {
    const t = FROM + n / 30;
    let d = '';
    while (i < s.output.length && s.output[i][0] <= t) d += s.output[i++][1];
    if (d || !n) await write(d);
    await page.locator('.xterm-screen').screenshot({ path: path.join(OUT, `term-${String(n).padStart(3, '0')}.png`) });
  }
  marks.term = { from: FROM, fps: 30, ...(await page.locator('.xterm-screen').boundingBox()), rows: s.rows, cols: s.cols };
  await browser.close();
}

// node capture.cjs [code] [site] [terminal]: all of them, or only these.
(async () => {
  const parts = { code, site, terminal };
  const file = path.join(OUT, 'marks.json');
  fs.mkdirSync(OUT, { recursive: true });
  if (fs.existsSync(file)) Object.assign(marks, JSON.parse(fs.readFileSync(file)));
  for (const name of process.argv.length > 2 ? process.argv.slice(2) : Object.keys(parts)) await parts[name]();
  fs.writeFileSync(file, JSON.stringify(marks, null, 1));
  process.exit();
})().catch((e) => { console.error(e); process.exit(1); });
