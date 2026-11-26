import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const projectRoot = fileURLToPath(new URL("../", import.meta.url));
const screenshotPath = join(projectRoot, "screenshots", "bigfive.png");
const pageUrl = "http://localhost:1420/big%20five";

await mkdir(join(projectRoot, "screenshots"), { recursive: true });

async function isPageAvailable() {
  try {
    const response = await fetch(pageUrl);
    return response.ok;
  } catch {
    return false;
  }
}

async function waitForPage(server) {
  const timeoutAt = Date.now() + 30_000;

  while (Date.now() < timeoutAt) {
    if (server?.exitCode !== null && server?.exitCode !== undefined) {
      throw new Error(`Vite exited before becoming ready (code ${server.exitCode}).`);
    }

    if (await isPageAvailable()) return;
    await new Promise((resolve) => setTimeout(resolve, 500));
  }

  throw new Error(`Timed out waiting for the page at ${pageUrl}.`);
}

let server;
let browser;

try {
  if (!(await isPageAvailable())) {
    server = spawn(
      process.execPath,
      [join(projectRoot, "node_modules", "vite", "bin", "vite.js"), "--host", "localhost"],
      { cwd: projectRoot, stdio: "inherit" }
    );
    await waitForPage(server);
  }

  browser = await chromium.launch();
  const page = await browser.newPage({
    viewport: { width: 1440, height: 900 }
  });
  await page.goto(pageUrl, { waitUntil: "networkidle" });
  await page.screenshot({ path: screenshotPath, fullPage: true });
  console.log(`Screenshot saved to ${screenshotPath}`);
} finally {
  await browser?.close();
  if (server && server.exitCode === null) {
    server.kill();
    await new Promise((resolve) => server.once("exit", resolve));
  }
}
