const http = require("http");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { spawn } = require("child_process");

const PORT = Number(process.env.PORT || 4173);
const ROOT_DIR = __dirname;
const REAL_ROOT_DIR = fs.realpathSync(ROOT_DIR);
const REPO_ROOT = path.resolve(__dirname, "..", "..");
const MAX_BODY_BYTES = 1_000_000;
const MAX_CONCURRENT_RUNS = 4;
const PUBLIC_STATIC_FILES = new Set(["index.html", "main.js", "styles.css"]);
const PUBLIC_STATIC_DIRS = new Set(["pkg"]);
let activeRuns = 0;
let currentRunner = runIzelSource;
function setRunner(fn) {
  currentRunner = typeof fn === "function" ? fn : runIzelSource;
}

function contentTypeFor(filePath) {
  if (filePath.endsWith(".html")) return "text/html; charset=utf-8";
  if (filePath.endsWith(".js")) return "text/javascript; charset=utf-8";
  if (filePath.endsWith(".css")) return "text/css; charset=utf-8";
  if (filePath.endsWith(".json")) return "application/json; charset=utf-8";
  if (filePath.endsWith(".wasm")) return "application/wasm";
  if (filePath.endsWith(".map")) return "application/json; charset=utf-8";
  if (filePath.endsWith(".ico")) return "image/x-icon";
  if (filePath.endsWith(".png")) return "image/png";
  if (filePath.endsWith(".svg")) return "image/svg+xml";
  return "text/plain; charset=utf-8";
}

function sendJson(res, statusCode, payload) {
  if (res.headersSent || res.writableEnded || res.destroyed) {
    return;
  }
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": Buffer.byteLength(body),
  });
  res.end(body);
}

function readRequestBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    let settled = false;

    req.on("data", (chunk) => {
      if (settled) return;
      size += chunk.length;
      if (size > MAX_BODY_BYTES) {
        settled = true;
        req.pause();
        const err = new Error("request body too large");
        err.code = "PAYLOAD_TOO_LARGE";
        reject(err);
        return;
      }
      chunks.push(chunk);
    });

    req.on("end", () => {
      if (!settled) {
        settled = true;
        resolve(Buffer.concat(chunks).toString("utf8"));
      }
    });
    req.on("error", (err) => {
      if (!settled) {
        settled = true;
        reject(err);
      }
    });
  });
}

const MAX_OUTPUT_BYTES = 1_000_000;

function killProcessTree(child) {
  if (!child || !child.pid) return;
  try {
    if (process.platform === "win32") {
      const killer = spawn("taskkill", ["/pid", String(child.pid), "/T", "/F"], {
        stdio: "ignore",
      });
      killer.on("error", () => {});
    } else {
      process.kill(-child.pid, "SIGKILL");
    }
  } catch {
    try {
      child.kill("SIGKILL");
    } catch {}
  }
}

function runIzelSource(source) {
  return new Promise((resolve) => {
    let tempDir = null;
    let sourcePath = null;
    const cleanup = () => {
      if (!tempDir) return;
      try {
        fs.rmSync(tempDir, { recursive: true, force: true });
      } catch {}
    };

    try {
      tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "izel-playground-"));
      sourcePath = path.join(tempDir, "playground.iz");
      fs.writeFileSync(sourcePath, source, "utf8");
    } catch (err) {
      cleanup();
      resolve({
        ok: false,
        status: null,
        signal: null,
        stdout: "",
        stderr: "",
        error: String(err.message || err),
      });
      return;
    }

    const releaseBin = path.join(REPO_ROOT, "target", "release", process.platform === "win32" ? "izelc.exe" : "izelc");
    const debugBin = path.join(REPO_ROOT, "target", "debug", process.platform === "win32" ? "izelc.exe" : "izelc");
    const prebuiltBin = fs.existsSync(releaseBin) ? releaseBin : (fs.existsSync(debugBin) ? debugBin : null);

    const cmd = prebuiltBin || "bash";
    const args = prebuiltBin
      ? ["--run", sourcePath]
      : [
          "tools/ci/with_llvm_env.sh",
          "cargo",
          "run",
          "-p",
          "izel_driver",
          "--",
          "--run",
          sourcePath,
        ];

    let child;
    try {
      child = spawn(cmd, args, {
        cwd: REPO_ROOT,
        detached: process.platform !== "win32",
      });
    } catch (err) {
      cleanup();
      resolve({
        ok: false,
        status: null,
        signal: null,
        stdout: "",
        stderr: "",
        error: String(err.message || err),
      });
      return;
    }
    let stdout = "";
    let stderr = "";
    let stdoutBytes = 0;
    let stderrBytes = 0;
    let settled = false;
    let timedOut = false;
    let outputLimitExceeded = false;

    const finish = (payload) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      cleanup();
      resolve(payload);
    };

    const timer = setTimeout(() => {
      timedOut = true;
      killProcessTree(child);
    }, 120_000);

    const appendOutput = (isErr, chunk) => {
      if (outputLimitExceeded) return;
      const chunkBytes = Buffer.byteLength(chunk, "utf8");
      if (isErr) {
        if (stderrBytes + chunkBytes > MAX_OUTPUT_BYTES) {
          stderr += "\n[stderr truncated: output limit exceeded]";
          outputLimitExceeded = true;
          killProcessTree(child);
          return;
        }
        stderr += chunk;
        stderrBytes += chunkBytes;
      } else {
        if (stdoutBytes + chunkBytes > MAX_OUTPUT_BYTES) {
          stdout += "\n[stdout truncated: output limit exceeded]";
          outputLimitExceeded = true;
          killProcessTree(child);
          return;
        }
        stdout += chunk;
        stdoutBytes += chunkBytes;
      }
    };

    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => appendOutput(false, chunk));
    child.stderr.on("data", (chunk) => appendOutput(true, chunk));

    child.on("error", (err) => {
      finish({
        ok: false,
        status: null,
        signal: null,
        stdout,
        stderr,
        error: String(err.message || err),
      });
    });

    child.on("close", (code, signal) => {
      const error = timedOut
        ? "execution timed out after 120000ms"
        : outputLimitExceeded
          ? `execution output exceeded ${MAX_OUTPUT_BYTES} bytes`
          : null;
      finish({
        ok: !timedOut && !outputLimitExceeded && code === 0,
        status: code,
        signal,
        stdout,
        stderr,
        error,
      });
    });
  });
}

function isAllowedLocalHost(hostHeader) {
  if (!hostHeader) return false;
  const raw = String(hostHeader).trim();
  if (!raw || /[/?#@\s]/.test(raw)) return false;
  try {
    const parsed = new URL(`http://${raw}`);
    const lowerRaw = raw.toLowerCase();
    return (
      (parsed.host === lowerRaw || `${parsed.host}:80` === lowerRaw) &&
      parsed.pathname === "/" &&
      !parsed.search &&
      !parsed.hash &&
      (parsed.hostname === "localhost" ||
        parsed.hostname === "127.0.0.1" ||
        parsed.hostname === "[::1]")
    );
  } catch {
    return false;
  }
}

function isAllowedLocalOrigin(origin) {
  if (!origin) return true;
  try {
    const parsed = new URL(origin);
    return (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      (parsed.hostname === "localhost" ||
        parsed.hostname === "127.0.0.1" ||
        parsed.hostname === "[::1]")
    );
  } catch {
    return false;
  }
}

function isJsonContentType(headerValue) {
  const mediaType = String(headerValue || "")
    .split(";")[0]
    .trim()
    .toLowerCase();
  return mediaType === "application/json";
}

async function handleRuntimeRequest(req, res) {
  if (!isAllowedLocalHost(req.headers.host)) {
    sendJson(res, 403, { ok: false, error: "non-local Host header forbidden" });
    return;
  }
  const origin = req.headers.origin;
  if (!isAllowedLocalOrigin(origin)) {
    sendJson(res, 403, { ok: false, error: "cross-origin runtime request forbidden" });
    return;
  }
  if (!isJsonContentType(req.headers["content-type"])) {
    sendJson(res, 415, { ok: false, error: "Content-Type must be application/json" });
    return;
  }

  let body;
  try {
    body = await readRequestBody(req);
  } catch (error) {
    if (res.headersSent || res.writableEnded || res.destroyed) {
      return;
    }
    if (error && error.code === "PAYLOAD_TOO_LARGE") {
      const payloadStr = JSON.stringify({ ok: false, error: String(error.message || error) });
      res.writeHead(413, {
        "Content-Type": "application/json; charset=utf-8",
        "Content-Length": Buffer.byteLength(payloadStr),
        "Cache-Control": "no-store",
        Connection: "close",
      });
      res.on("finish", () => req.destroy());
      res.end(payloadStr);
      return;
    }
    sendJson(res, 400, { ok: false, error: String(error.message || error) });
    return;
  }

  let payload;
  try {
    payload = JSON.parse(body);
  } catch {
    sendJson(res, 400, { ok: false, error: "invalid JSON payload" });
    return;
  }

  if (!payload || typeof payload.source !== "string") {
    sendJson(res, 400, { ok: false, error: "payload.source must be a string" });
    return;
  }

  if (activeRuns >= MAX_CONCURRENT_RUNS) {
    sendJson(res, 429, { ok: false, error: "too many concurrent runtime executions" });
    return;
  }
  activeRuns += 1;
  try {
    const result = await currentRunner(payload.source);
    sendJson(res, result.ok ? 200 : 500, result);
  } catch (err) {
    sendJson(res, 500, { ok: false, error: String(err.message || err) });
  } finally {
    activeRuns -= 1;
  }
}

function safeResolveStaticPath(requestPath) {
  if (requestPath === "/izel_icon.png") {
    const iconPath = path.join(REPO_ROOT, "docs", "assets", "izel_icon.png");
    try {
      return fs.realpathSync(iconPath);
    } catch {
      return null;
    }
  }
  const rawPath = requestPath === "/" ? "/index.html" : requestPath;
  let decoded;
  try {
    decoded = decodeURIComponent(rawPath);
  } catch {
    return null;
  }
  if (decoded.includes("\0")) {
    return null;
  }
  const normalized = path.normalize(decoded).replace(/^([.][.][/\\])+/, "");
  const absolute = path.resolve(ROOT_DIR, `.${normalized}`);

  if (absolute !== ROOT_DIR && !absolute.startsWith(ROOT_DIR + path.sep)) {
    return null;
  }

  try {
    const realTarget = fs.realpathSync(absolute);
    if (!realTarget.startsWith(REAL_ROOT_DIR + path.sep)) {
      return null;
    }
    const rel = path.relative(REAL_ROOT_DIR, realTarget);
    const parts = rel.split(path.sep);
    const isAllowed =
      (parts.length === 1 && PUBLIC_STATIC_FILES.has(parts[0])) ||
      (parts.length >= 2 && PUBLIC_STATIC_DIRS.has(parts[0]));
    if (!isAllowed) {
      return null;
    }
    if (fs.statSync(realTarget).isFile()) {
      return realTarget;
    }
  } catch {
    return null;
  }

  return null;
}

function serveStatic(req, res, pathname) {
  const filePath = safeResolveStaticPath(pathname);
  if (!filePath) {
    res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
    res.end("Not Found");
    return;
  }

  try {
    if (req.method === "HEAD") {
      const stat = fs.statSync(filePath);
      res.writeHead(200, {
        "Content-Type": contentTypeFor(filePath),
        "Content-Length": stat.size,
      });
      res.end();
      return;
    }

    const data = fs.readFileSync(filePath);
    res.writeHead(200, {
      "Content-Type": contentTypeFor(filePath),
      "Content-Length": data.length,
    });
    res.end(data);
  } catch (err) {
    const code = err && err.code === "ENOENT" ? 404 : 500;
    res.writeHead(code, { "Content-Type": "text/plain; charset=utf-8" });
    res.end(code === 404 ? "Not Found" : "Internal Server Error");
  }
}

const server = http.createServer(async (req, res) => {
  let url;
  try {
    url = new URL(req.url, "http://localhost");
  } catch {
    res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
    res.end("Bad Request");
    return;
  }

  if (url.pathname === "/api/run") {
    if (req.method === "POST") {
      try {
        await handleRuntimeRequest(req, res);
      } catch (err) {
        sendJson(res, 500, { ok: false, error: String((err && err.message) || err) });
      }
      return;
    }
    res.writeHead(405, {
      "Content-Type": "text/plain; charset=utf-8",
      Allow: "POST",
    });
    res.end("Method Not Allowed");
    return;
  }

  if (req.method === "GET" || req.method === "HEAD") {
    serveStatic(req, res, url.pathname);
    return;
  }

  res.writeHead(405, {
    "Content-Type": "text/plain; charset=utf-8",
    Allow: "GET, HEAD",
  });
  res.end("Method Not Allowed");
});

const HOST = process.env.HOST || "127.0.0.1";
if (require.main === module) {
  server.listen(PORT, HOST, () => {
    console.log(`Izel playground server running on http://${HOST}:${PORT}`);
    console.log("Runtime endpoint: POST /api/run");
  });
}

module.exports = {
  server,
  isAllowedLocalHost,
  isAllowedLocalOrigin,
  isJsonContentType,
  safeResolveStaticPath,
  setRunner,
  MAX_CONCURRENT_RUNS,
};
