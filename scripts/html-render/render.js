// Renders one HTML page to a PNG frame sequence with Chromium.
//
// Opencut Reinforced owns no browser and no JavaScript runtime: Chromium loads the
// page, runs its own CSS and JS, and this script captures one frame per step. OR
// only ever sees the frames this produces plus the provenance record beside them,
// so the page stays the thing the user edits.
//
// This is the HTML/CSS/JS adapter the code-to-video row names. It is a SIDECAR for
// the same reason the Lottie and glTF routes are: the review that governs this
// project refuses a JavaScript runtime and a second renderer beside wgpu inside the
// product, and a browser is both. Nothing here enters `or_core`.
//
// Usage: node render.js <page.html> <frame-dir> [frames] [width] [height]
const fs = require('fs');
const path = require('path');
// The app installs this renderer into the folder it owns for companions and then
// points OR_COMPANION_DIR at it, so the same script works whether it was installed
// by hand beside this file or by the panel's one-click setup. This is the Lottie
// script's own resolution order, and it is not optional: the package is installed in
// the COMPANION folder, which is not the folder this script runs from.
function requirePuppeteer() {
  const folder = process.env.OR_COMPANION_DIR;
  if (folder) {
    try {
      return require(path.join(folder, 'node_modules', 'puppeteer'));
    } catch (error) {
      if (error.code !== 'MODULE_NOT_FOUND') throw error;
    }
  }
  return require('puppeteer');
}
const puppeteer = requirePuppeteer();

const [, , input, outDir, frames = 90, width = 1280, height = 720] = process.argv;
if (!input || !outDir) {
  console.error('usage: node render.js <page.html> <frame-dir> [frames] [width] [height]');
  process.exit(2);
}
const frameCount = Number(frames);
if (!Number.isInteger(frameCount) || frameCount <= 0) {
  console.error(`frames must be a positive whole number, not ${frames}`);
  process.exit(2);
}

function chromePath() {
  if (process.env.OR_CHROME_PATH) return process.env.OR_CHROME_PATH;
  return [
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    'C:/Program Files/Google/Chrome/Application/chrome.exe',
  ].find((candidate) => fs.existsSync(candidate));
}

// The page is loaded from its OWN folder so a relative stylesheet, script or image
// beside it resolves the way it does when the person opens the file. A page inlined
// into a data URL would silently lose every relative reference, which is the
// difference between "my animation did not render" and "the browser could not find
// my files" — and the second is the answer a person can act on.
const pagePath = path.resolve(input);
const pageUrl = `file://${pagePath.split(path.sep).join('/')}`;

// A page may drive its own animation by defining `window.frame(index)`, which is
// called before each capture. A page that defines nothing is captured as a still:
// one screenshot repeated, which is what a static page IS rather than an error.
//
// The contract is deliberately the same one the glTF renderer uses, so a person who
// has written one knows the other.
//
// A page whose drawing code is an ES MODULE works through the same door: the module runs,
// its `window.frame` is found, and every capture sees the index. That matters because
// p5.js, D3, Three.js and PixiJS all load as modules — a capture path that could not reach
// one would make each of them need an adapter of its own. Three.js and PixiJS draw into a
// canvas rather than the DOM, which a screenshot captures the same way.
// `scripts/html-render/or-module-title.html` is the fixture, and it is a CANVAS because
// that is what those libraries draw into.
const driver = `
window.__orFrame = (index) => {
  if (typeof window.frame === 'function') { window.frame(index); return true; }
  return false;
};
window.__orReady = true;
`;

(async () => {
  const executable = chromePath();
  const browser = await puppeteer.launch(
    executable
      ? { executablePath: executable, args: ['--no-sandbox', '--allow-file-access-from-files'] }
      : { args: ['--no-sandbox', '--allow-file-access-from-files'] },
  );
  const tab = await browser.newPage();
  // Armed BEFORE the page loads: a script error during load is the commonest way a
  // page renders a blank sheet, and a counter attached afterwards would miss exactly
  // the error a person needs told about.
  let pageErrors = 0;
  tab.on('console', (message) => console.log('[page]', message.text()));
  tab.on('pageerror', (error) => {
    pageErrors += 1;
    console.log('[pageerror]', error.message);
  });
  await tab.setViewport({
    width: Number(width),
    height: Number(height),
    deviceScaleFactor: 1,
  });
  // A page that is not there is reported before the browser is asked: the renderer's own
  // `ERR_FILE_NOT_FOUND` names a URL rather than a path, and the answer a person needs is
  // which FILE was looked for. This also means the check runs on the host that owns the
  // file rather than in the sandbox the page is loaded through.
  if (!fs.existsSync(pagePath)) {
    console.error(`the page is not there: ${pagePath}`);
    process.exit(2);
  }
  await tab.goto(pageUrl, { waitUntil: 'load' });
  // Injected AFTER load so the page's own `window.frame` exists by the time the
  // driver closes over it.
  await tab.evaluate(driver);
  // A page that fails to parse still loads, so a screenshot would capture a blank
  // sheet and the run would report success. The page error count is the only signal,
  // and it was armed above rather than here — see the note at `newPage`.
  fs.mkdirSync(outDir, { recursive: true });
  for (let index = 0; index < frameCount; index += 1) {
    await tab.evaluate((i) => window.__orFrame(i), index);
    const framePath = path.join(outDir, `frame-${String(index).padStart(4, '0')}.png`);
    await tab.screenshot({ path: framePath });
  }
  await browser.close();
  if (pageErrors > 0) {
    // The frames are kept: a person can look at what did render, and the caller is
    // told the run was not clean rather than being handed a silent success.
    console.error(`the page reported ${pageErrors} script error(s); the frames are kept`);
    process.exit(1);
  }
  console.log(`rendered ${frames} frames into ${outDir}`);
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
