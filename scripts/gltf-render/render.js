// Renders one glTF or GLB file to a PNG frame sequence with Chromium and three.js.
//
// The model is the source: a .gltf is read as text, a .glb as its binary bytes, and
// both are handed to three.js's own GLTFLoader. When the file carries animation
// clips, the mixer plays them across the frame range; a model with no animation
// gets a turntable so a still model still moves. The camera fits the model's own
// bounding box, and the canvas is the size the job asked for rather than a fixed
// 16:9 box inside it.
const fs = require('fs');
const path = require('path');
const puppeteer = require('puppeteer');

const [, , input, outDir, framesArg = 90, widthArg = 1280, heightArg = 720, modeArg = 'auto'] =
  process.argv;
if (!input || !outDir) {
  console.error(
    'usage: node render.js <model.gltf|glb> <frame-dir> [frames] [width] [height] [auto|turntable|animation|still]',
  );
  process.exit(2);
}
const frames = Number(framesArg);
const width = Number(widthArg);
const height = Number(heightArg);
const mode = modeArg;
if (!Number.isInteger(frames) || frames <= 0 || width <= 0 || height <= 0) {
  console.error(`frames, width and height must be positive, got ${framesArg} ${widthArg} ${heightArg}`);
  process.exit(2);
}
const modelPath = path.resolve(input);
if (!fs.existsSync(modelPath)) {
  console.error(`the model is not there: ${modelPath}`);
  process.exit(2);
}

// `three` publishes no `exports` map for these builds, so they are read from
// the folder this script is installed in rather than through require.resolve.
const vendor = path.join(__dirname, 'node_modules', 'three');
const three = fs.readFileSync(path.join(vendor, 'build', 'three.min.js'), 'utf8');
const loader = fs.readFileSync(
  path.join(vendor, 'examples', 'js', 'loaders', 'GLTFLoader.js'),
  'utf8',
);
const raw = fs.readFileSync(modelPath);
const isBinary = raw.length >= 4 && raw.toString('ascii', 0, 4) === 'glTF';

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

// The scripts are injected by token rather than by template interpolation:
// three.min.js contains backticks and `${`, which would end the template.
// The model travels as base64 because a binary GLB cannot be embedded as a JS
// string, and the same decode path works for JSON text and binary alike.
const modelBase64 = raw.toString('base64');
const html = [
  '<!doctype html><html><head><meta charset="utf-8">',
  '<style>html,body{margin:0;background:#0b0b0d}canvas{display:block}</style></head>',
  '<body><script>__THREE__</script><script>__LOADER__</script><script>',
  'const scene = new THREE.Scene();',
  `const camera = new THREE.PerspectiveCamera(35, ${width} / ${height}, 0.01, 10000);`,
  'camera.position.set(3.4, 2.6, 4.2);',
  'camera.lookAt(0, 0, 0);',
  'const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });',
  `renderer.setSize(${width}, ${height});`,
  'renderer.setPixelRatio(1);',
  'document.body.appendChild(renderer.domElement);',
  'scene.add(new THREE.HemisphereLight(0xffffff, 0x202028, 1.1));',
  'const key = new THREE.DirectionalLight(0xffffff, 1.4);',
  'key.position.set(2.5, 4, 3);',
  'scene.add(key);',
  'const root = new THREE.Group();',
  'scene.add(root);',
  `const MODE = ${JSON.stringify(mode)};`,
  `const FRAMES = ${frames};`,
  'let mixer = null;',
  'let clipDuration = 1;',
  'window.frame = (index) => {',
  '  if (mixer) {',
  '    mixer.setTime((index / FRAMES) * clipDuration);',
  '  } else if (MODE !== "still") {',
  '    root.rotation.y = (index / FRAMES) * Math.PI * 2;',
  '    root.rotation.x = 0.22;',
  '  }',
  '  renderer.render(scene, camera);',
  '  return true;',
  '};',
  'window.ready = false;',
  'window.errorText = "";',
  'window.cameraSpec = null;',
  `const base64 = ${JSON.stringify(modelBase64)};`,
  'const binary = atob(base64);',
  'const bytes = new Uint8Array(binary.length);',
  'for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);',
  'const frameModel = () => {',
  '  const spec = window.cameraSpec;',
  '  if (spec && typeof spec === "object") {',
  '    const az = ((spec.azimuth_degrees || 0) * Math.PI) / 180;',
  '    const el = ((spec.elevation_degrees || 0) * Math.PI) / 180;',
  '    const target = new THREE.Vector3(...(spec.target || [0, 0, 0]));',
  '    const distance = Math.max(Number(spec.distance) || 4.8, 0.1);',
  '    camera.fov = Number(spec.fov_degrees) || 35;',
  '    camera.position.set(',
  '      target.x + distance * Math.cos(el) * Math.sin(az),',
  '      target.y + distance * Math.sin(el),',
  '      target.z + distance * Math.cos(el) * Math.cos(az),',
  '    );',
  '    camera.near = Math.max(distance / 1000, 0.0001);',
  '    camera.far = distance * 20;',
  '    camera.updateProjectionMatrix();',
  '    camera.lookAt(target);',
  '    return;',
  '  }',
  '  const box = new THREE.Box3().setFromObject(root);',
  '  if (box.isEmpty()) return;',
  '  const size = new THREE.Vector3();',
  '  const center = new THREE.Vector3();',
  '  box.getSize(size);',
  '  box.getCenter(center);',
  '  const radius = Math.max(size.x, size.y, size.z, 0.001);',
  '  const distance = radius * 2.8;',
  '  camera.position.set(center.x + distance * 0.55, center.y + distance * 0.42, center.z + distance * 0.72);',
  '  camera.near = Math.max(radius / 1000, 0.0001);',
  '  camera.far = distance * 20;',
  '  camera.updateProjectionMatrix();',
  '  camera.lookAt(center);',
  '};',
  'new THREE.GLTFLoader().parse(bytes.buffer, "", (gltf) => {',
  '  root.add(gltf.scene);',
  '  const parsed = gltf.parser && gltf.parser.json ? gltf.parser.json : {};',
  '  window.cameraSpec = parsed.extras && parsed.extras.orCamera ? parsed.extras.orCamera : null;',
  '  const clips = gltf.animations || [];',
  '  if (clips.length && MODE !== "turntable" && MODE !== "still") {',
  '    mixer = new THREE.AnimationMixer(gltf.scene);',
  '    clips.forEach((clip) => {',
  '      clipDuration = Math.max(clipDuration, clip.duration || 0);',
  '      mixer.clipAction(clip).play();',
  '    });',
  '  }',
  '  frameModel();',
  '  window.ready = true;',
  '}, (error) => { window.errorText = String(error && (error.message || error)); console.error("gltf", window.errorText); window.ready = true; });',
  '</script></body></html>',
]
  .join('\n')
  .split('__THREE__')
  .join(three)
  .split('__LOADER__')
  .join(loader);

(async () => {
  const executable = chromePath();
  const browser = await puppeteer.launch(
    executable
      ? { executablePath: executable, args: ['--no-sandbox'] }
      : { args: ['--no-sandbox'] },
  );
  try {
    const page = await browser.newPage();
    page.on('console', (message) => console.log('[page]', message.text()));
    page.on('pageerror', (error) => console.log('[pageerror]', error.message));
    await page.setViewport({ width, height, deviceScaleFactor: 1 });
    await page.setContent(html, { waitUntil: 'load' });
    await page.waitForFunction('window.ready === true', { timeout: 20000 });
    const errorText = await page.evaluate(() => window.errorText || '');
    if (errorText) {
      throw new Error(`the glTF loader refused the model: ${errorText}`);
    }
    fs.mkdirSync(outDir, { recursive: true });
    for (let index = 0; index < frames; index += 1) {
      await page.evaluate((i) => window.frame(i), index);
      const file = path.join(outDir, `frame-${String(index).padStart(4, '0')}.png`);
      await page.screenshot({ path: file });
    }
    console.log(`rendered ${frames} frames into ${outDir}`);
  } finally {
    await browser.close();
  }
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
