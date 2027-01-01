const assert = require("assert");
const http = require("http");
const {
  server,
  isAllowedLocalHost,
  isAllowedLocalOrigin,
  isJsonContentType,
  safeResolveStaticPath,
  setRunner,
  MAX_CONCURRENT_RUNS,
} = require("./server");

function request(port, method, reqPath, headers = {}, body = null) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: "127.0.0.1", port, method, path: reqPath, headers },
      (res) => {
        let data = "";
        res.on("data", (c) => (data += c));
        res.on("end", () => resolve({ status: res.statusCode, headers: res.headers, body: data }));
      }
    );
    req.on("error", reject);
    if (body !== null) req.write(body);
    req.end();
  });
}

async function run() {
  assert.strictEqual(isJsonContentType("application/json"), true);
  assert.strictEqual(isJsonContentType("application/json; charset=utf-8"), true);
  assert.strictEqual(isJsonContentType("application/json-evil"), false);
  assert.strictEqual(isJsonContentType("text/plain"), false);

  assert.strictEqual(isAllowedLocalHost("127.0.0.1:4173"), true);
  assert.strictEqual(isAllowedLocalHost("localhost:4173"), true);
  assert.strictEqual(isAllowedLocalHost("[::1]:4173"), true);
  assert.strictEqual(isAllowedLocalHost("evil.example:4173"), false);
  assert.strictEqual(isAllowedLocalHost("localhost/evil"), false);
  assert.strictEqual(isAllowedLocalHost("localhost?a=1"), false);
  assert.strictEqual(isAllowedLocalHost("127.0.0.1#x"), false);
  assert.strictEqual(isAllowedLocalHost(""), false);

  assert.strictEqual(isAllowedLocalOrigin(undefined), true);
  assert.strictEqual(isAllowedLocalOrigin("http://127.0.0.1:4173"), true);
  assert.strictEqual(isAllowedLocalOrigin("https://evil.example"), false);

  assert.ok(safeResolveStaticPath("/"), "root should resolve to index.html");
  assert.ok(safeResolveStaticPath("/main.js"), "main.js should be allowed");
  assert.ok(safeResolveStaticPath("/izel_icon.png"), "bundled izel_icon.png should be allowed");
  assert.strictEqual(safeResolveStaticPath("/server.js"), null, "server.js must not be exposed");
  assert.strictEqual(safeResolveStaticPath("/package.json"), null, "package.json must not be exposed");
  assert.strictEqual(safeResolveStaticPath("/wasm/Cargo.toml"), null, "wasm/Cargo.toml must not be exposed");
  assert.strictEqual(safeResolveStaticPath("/../README.md"), null, "parent traversal must be blocked");

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  try {
    const okIndex = await request(port, "GET", "/");
    assert.strictEqual(okIndex.status, 200);

    const blockedServerJs = await request(port, "GET", "/server.js");
    assert.strictEqual(blockedServerJs.status, 404);

    const badOrigin = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: `127.0.0.1:${port}`,
        Origin: "https://attacker.example",
        "Content-Type": "application/json",
      },
      JSON.stringify({ source: "forge main() {}" })
    );
    assert.strictEqual(badOrigin.status, 403);

    const badHost = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: "rebind.example",
        "Content-Type": "application/json",
      },
      JSON.stringify({ source: "forge main() {}" })
    );
    assert.strictEqual(badHost.status, 403);

    const badContentType = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: `127.0.0.1:${port}`,
        "Content-Type": "application/json-evil",
      },
      JSON.stringify({ source: "forge main() {}" })
    );
    assert.strictEqual(badContentType.status, 415);

    const badJson = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: `127.0.0.1:${port}`,
        "Content-Type": "application/json; charset=utf-8",
      },
      "{not-json"
    );
    assert.strictEqual(badJson.status, 400);

    const headIndex = await request(port, "HEAD", "/");
    assert.strictEqual(headIndex.status, 200);
    assert.strictEqual(headIndex.body, "");

    const badMethod = await request(port, "DELETE", "/");
    assert.strictEqual(badMethod.status, 405);

    const hugeBody = JSON.stringify({ source: "a".repeat(1_100_000) });
    const tooLarge = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: `127.0.0.1:${port}`,
        "Content-Type": "application/json",
      },
      hugeBody
    );
    assert.strictEqual(tooLarge.status, 413);
    assert.strictEqual(tooLarge.headers.connection, "close");
    assert.strictEqual(tooLarge.headers["cache-control"], "no-store");
    const tooLargeJson = JSON.parse(tooLarge.body);
    assert.strictEqual(tooLargeJson.ok, false);
    assert.match(tooLargeJson.error, /too large/i);

    assert.strictEqual(isAllowedLocalHost("localhost:80"), true);
    assert.strictEqual(isAllowedLocalHost("127.0.0.1:80"), true);
    assert.strictEqual(isAllowedLocalHost("[::1]:80"), true);

    const getApiRun = await request(port, "GET", "/api/run");
    assert.strictEqual(getApiRun.status, 405);
    assert.strictEqual(getApiRun.headers.allow, "POST");
    const headApiRun = await request(port, "HEAD", "/api/run");
    assert.strictEqual(headApiRun.status, 405);
    assert.strictEqual(headApiRun.headers.allow, "POST");

    const nonStringSource = await request(
      port,
      "POST",
      "/api/run",
      {
        Host: `127.0.0.1:${port}`,
        "Content-Type": "application/json",
      },
      JSON.stringify({ source: 12345 })
    );
    assert.strictEqual(nonStringSource.status, 400);

    // Deterministic MAX_CONCURRENT_RUNS saturation test -> HTTP 429
    const releases = [];
    setRunner(
      () =>
        new Promise((resolve) => {
          releases.push(() => resolve({ ok: true, stdout: "ok", stderr: "" }));
        })
    );
    try {
      const inFlight = [];
      for (let i = 0; i < MAX_CONCURRENT_RUNS; i++) {
        inFlight.push(
          request(
            port,
            "POST",
            "/api/run",
            {
              Host: `127.0.0.1:${port}`,
              "Content-Type": "application/json",
            },
            JSON.stringify({ source: "forge main() {}" })
          )
        );
      }
      while (releases.length < MAX_CONCURRENT_RUNS) {
        await new Promise((r) => setTimeout(r, 5));
      }
      const saturated = await request(
        port,
        "POST",
        "/api/run",
        {
          Host: `127.0.0.1:${port}`,
          "Content-Type": "application/json",
        },
        JSON.stringify({ source: "forge main() {}" })
      );
      assert.strictEqual(saturated.status, 429);
      for (const rel of releases) rel();
      const completed = await Promise.all(inFlight);
      for (const r of completed) assert.strictEqual(r.status, 200);

      // Rejected runner promise must return 500 and release activeRuns in finally
      setRunner(() => Promise.reject(new Error("runner boom")));
      const failedRun = await request(
        port,
        "POST",
        "/api/run",
        {
          Host: `127.0.0.1:${port}`,
          "Content-Type": "application/json",
        },
        JSON.stringify({ source: "forge main() {}" })
      );
      assert.strictEqual(failedRun.status, 500);
      setRunner(() => Promise.resolve({ ok: true, stdout: "recovered", stderr: "" }));
      const recoveredRun = await request(
        port,
        "POST",
        "/api/run",
        {
          Host: `127.0.0.1:${port}`,
          "Content-Type": "application/json",
        },
        JSON.stringify({ source: "forge main() {}" })
      );
      assert.strictEqual(recoveredRun.status, 200);
    } finally {
      setRunner(null);
    }

  // v0.82.0: static 405 includes Allow: GET, HEAD
  const putStatic = await request(port, "PUT", "/index.html", { Host: `127.0.0.1:${port}` });
  assert.strictEqual(putStatic.status, 405);
  assert.strictEqual(putStatic.headers.allow, "GET, HEAD");

  // v0.82.0: /izel_icon.png served cleanly as image/png
  const iconRes = await request(port, "GET", "/izel_icon.png", { Host: `127.0.0.1:${port}` });
  assert.strictEqual(iconRes.status, 200);
  assert.strictEqual(iconRes.headers["content-type"], "image/png");

  // v0.82.0: aborted/errored request stream returns cleanly without crashing server
  await new Promise((resolve) => {
    const req = http.request({
      hostname: "127.0.0.1",
      port,
      method: "POST",
      path: "/api/run",
      headers: {
        Host: `127.0.0.1:${port}`,
        "Content-Type": "application/json",
        "Content-Length": "100",
      },
    });
    req.on("error", () => resolve());
    req.write('{"source":');
    setTimeout(() => {
      req.destroy();
      resolve();
    }, 30);
  });
  const postAbort = await request(port, "GET", "/index.html", { Host: `127.0.0.1:${port}` });
  assert.strictEqual(postAbort.status, 200);

  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
  console.log("playground server tests passed");
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
