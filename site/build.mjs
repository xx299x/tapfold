import {cp, mkdir, rm} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import path from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const output = path.join(root, 'target/site');
await rm(output, {recursive: true, force: true});
await mkdir(path.join(output, 'assets'), {recursive: true});
for (const file of ['index.html', 'style.css', 'app.js']) {
  await cp(path.join(root, 'site', file), path.join(output, file));
}
for (const [source, name] of [['assets/tapfold.png','tapfold.png'],['docs/favorites.png','favorites.png'],['docs/keyboard.png','keyboard.png']]) {
  await cp(path.join(root, source), path.join(output, 'assets', name));
}
await cp(path.join(root, 'LICENSE'), path.join(output,'LICENSE.txt'));
const preview = path.join(output, 'preview');
await mkdir(preview);
for (const file of ['index.html', 'preview.js']) {
  await cp(path.join(root, 'site/preview', file), path.join(preview, file));
}
for (const screen of ['welcome', 'start', 'keyboard', 'caps', 'mouse', 'pad', 'windows', 'settings', 'sync', 'advanced', 'copy']) {
  for (const suffix of ['.webp', '-dark.webp']) {
    const file = screen + suffix;
    await cp(path.join(root, 'site/preview', file), path.join(preview, file));
  }
}
console.log(`Static site built: ${output}`);
