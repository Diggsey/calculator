// Tries the built page in a browser, as nothing else runs the web workers:
//     node gui/check.mjs gui/dist
// BROWSER is the program to use, if it isn't Chrome on the path.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";

const dist = process.argv[2];
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const server = createServer((request, response) => {
  const name = request.url === "/" ? "/index.html" : request.url;
  try {
    const body = readFileSync(join(dist, name));
    response.writeHead(200, { "content-type": types[extname(name)] ?? "application/octet-stream" }).end(body);
  } catch {
    // An empty one would be replaced by a page of the browser's own.
    response.writeHead(404).end("not found");
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const page = `http://127.0.0.1:${server.address().port}/`;

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const profile = mkdtempSync(join(tmpdir(), "calculator-"));
const flags = ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run"];
// There may be no graphics card.
flags.push("--no-sandbox", "--enable-unsafe-swiftshader", "--use-angle=swiftshader", "about:blank");
const browser = spawn(process.env.BROWSER ?? "google-chrome", flags, { stdio: ["ignore", "ignore", "pipe"] });

async function finish(problem) {
  console.log(problem ?? "the page works");
  browser.kill();
  server.close();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  process.exit(problem ? 1 : 0);
}
browser.on("error", (e) => finish(`the browser didn't start: ${e.message}`));
setTimeout(() => finish("it took too long"), 60_000);

const address = await new Promise((found) => {
  let text = "";
  browser.stderr.on("data", (data) => {
    text += data;
    const match = text.match(/ws:\/\/([^/]+)\//);
    if (match) found(match[1]);
  });
});
let target;
while (!target) {
  target = (await (await fetch(`http://${address}/json`)).json()).find((t) => t.type === "page");
}
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((done) => (socket.onopen = done));
const replies = new Map();
socket.onmessage = ({ data }) => {
  const { id, result } = JSON.parse(data);
  replies.get(id)?.(result);
};
let sent = 0;
const send = (method, params = {}) =>
  new Promise((done) => {
    replies.set(++sent, done);
    socket.send(JSON.stringify({ id: sent, method, params }));
  });
const evaluate = async (expression) => (await send("Runtime.evaluate", { expression })).result.value;

/// Opens the page, types some calculations or does something else between them, and returns
/// what is saved on leaving it.
async function visit(...calculations) {
  await send("Page.navigate", { url: page });
  while (!(await evaluate(`document.readyState === "complete" && !document.getElementById("loading")`))) await sleep(100);
  await sleep(500);
  for (const text of calculations) {
    if (typeof text === "function") {
      await text();
      continue;
    }
    for (const c of text) await send("Input.dispatchKeyEvent", { type: "keyDown", text: c, key: c });
    const enter = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 };
    await send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...enter });
    await send("Input.dispatchKeyEvent", { type: "keyUp", ...enter });
    await sleep(1500);
  }
  await send("Page.navigate", { url: `${page}nothing` });
  await sleep(500);
  return (await evaluate(`localStorage.getItem("calculator")`)) ?? "";
}

function expect(saved, ...wanted) {
  const missing = wanted.filter((text) => !saved.includes(text));
  if (missing.length) return finish(`${JSON.stringify(missing)} isn't in what was saved: ${saved}`);
}

await send("Page.enable");
await expect(await visit("x = 1/3", "x + 1/3"), "2/3");
// It starts others if they fail, which still know what is stored.
await send("Page.addScriptToEvaluateOnNewDocument", {
  source: `const all = [], Old = window.Worker;
    window.Worker = function (url) { const worker = new Old(url); all.push(worker); return worker };
    window.fail = () => all.splice(0).forEach((worker) => worker.dispatchEvent(new ErrorEvent("error")));`,
});
await expect(await visit("x * 6", () => evaluate("fail()"), "x * 9"), "2/3", 'Ok("2")', 'Ok("3")');
// Clicking an example works it out without losing what was being typed.
await expect(await visit(() => evaluate(`document.querySelector("#more button").click()`), "1/9"), "cos(π/7)", 'Ok("0")', "1/9");
// Without workers it says so, and keeps what is stored.
await send("Page.addScriptToEvaluateOnNewDocument", { source: "delete window.Worker" });
await expect(await visit("x + 5"), "be started here", "x\\t1/3");
await finish();
