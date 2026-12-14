// A static file server for a packaged web app, used by `scripts/screenshot.sh`:
// `node scripts/serve-web.mjs <dir> [port]`. It serves `dir`, sends `.wasm` as
// `application/wasm` (the runtime streams it in) and answers `index.html` for
// the page's own paths.
import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, normalize, resolve } from "node:path";

const [dir, port = "8080"] = process.argv.slice(2);
if (!dir) throw new Error("usage: serve-web.mjs <dir> [port]");
const root = resolve(dir);

const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".wasm": "application/wasm",
  ".bin": "application/octet-stream",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".jpg": "image/jpeg",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
};

/** The file `path` names in `root`, the page's `index.html` for a directory. */
async function resolvePath(path) {
  const file = normalize(join(root, path));
  if (!file.startsWith(root)) return null;
  const found = await stat(file).catch(() => null);
  if (found?.isFile()) return file;
  if (found?.isDirectory()) {
    const index = join(file, "index.html");
    return (await stat(index).catch(() => null))?.isFile() ? index : null;
  }
  return null;
}

createServer(async (req, res) => {
  const { pathname } = new URL(req.url, "http://localhost");
  const file = (await resolvePath(pathname)) ?? (await resolvePath("index.html"));
  if (!file) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, {
    "content-type": types[extname(file)] ?? "application/octet-stream",
    "cache-control": "no-store",
  });
  createReadStream(file).pipe(res);
}).listen(Number(port), "127.0.0.1", function () {
  console.log(`serving ${root} at http://127.0.0.1:${this.address().port}`);
});
