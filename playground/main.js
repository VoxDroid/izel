const PRESETS = {
  hello: `draw std/io

forge main() -> int {
    println("Hello from Izel playground")
    give 0
}`,
  collections: `draw std/io
draw std::collections::*

shape Point {
    x: i32,
    y: i32,
}

forge main() -> int {
    let p = Point { x: 17, y: 25 }
    let ~v = Vec::new()
    v.push(p.x + p.y)
    println_int(v.len())
    give 0
}`,
  witness: `draw std/io

shape DemoWitness {
}

@proof forge prove_shape() -> Witness<DemoWitness> {
    Witness::<DemoWitness>::new()
}

forge verified_metric(n: i32, _w: Witness<DemoWitness>) -> i32 {
    give n - 3
}

forge main() -> int {
    let w = prove_shape()
    println_int(verified_metric(103, w))
    give 0
}`,
  fibonacci: `draw std/io

forge fib(n: i32) -> i32 {
    given n <= 1 {
        give n
    }
    give fib(n - 1) + fib(n - 2)
}

forge main() -> int {
    println_int(fib(10))
    give 0
}`,
};

async function loadPlayground() {
  const output = document.getElementById("output");
  const preset = document.getElementById("preset");
  const resetButton = document.getElementById("reset");
  const copyButton = document.getElementById("copySrc");
  const source = document.getElementById("source");

  const params = new URLSearchParams(window.location.search);
  const initialPreset = params.get("preset");
  if (initialPreset && PRESETS[initialPreset]) {
    preset.value = initialPreset;
    source.value = PRESETS[initialPreset];
  }

  preset.addEventListener("change", () => {
    const template = PRESETS[preset.value];
    if (template) {
      source.value = template;
    }
  });

  resetButton.addEventListener("click", () => {
    const template = PRESETS[preset.value] || PRESETS.hello;
    source.value = template;
    output.textContent = "Ready. Click Run to validate and execute.";
  });

  copyButton.addEventListener("click", () => {
    navigator.clipboard.writeText(source.value).then(() => {
      copyButton.textContent = "Copied!";
      setTimeout(() => { copyButton.textContent = "Copy Code"; }, 1400);
    });
  });

  try {
    const wasm = await import("./pkg/izel_playground.js");
    await wasm.default();

    const runButton = document.getElementById("run");

    const run = async () => {
      const frontend = wasm.repl_eval(source.value);
      output.textContent = `Frontend:\n${frontend}`;

      if (!frontend.includes("Status: typecheck passed")) {
        return;
      }

      output.textContent += "\n\nRuntime:\nChecking local /api/run endpoint...";

      try {
        const response = await fetch("/api/run", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
          },
          body: JSON.stringify({ source: source.value }),
        });

        const contentType = response.headers.get("content-type") || "";
        if (!response.ok || !contentType.includes("application/json")) {
          throw new Error("static host (no /api/run backend)");
        }

        const data = await response.json();

        const runtimeOutput = [
          data.ok ? "Status: run passed" : "Status: run failed",
          data.status !== null && data.status !== undefined
            ? `Exit: ${data.status}`
            : "Exit: unavailable",
          "--- stdout ---",
          data.stdout || "",
          "--- stderr ---",
          data.stderr || "",
        ]
          .filter(Boolean)
          .join("\n")
          .trimEnd();

        output.textContent = `Frontend:\n${frontend}\n\nRuntime:\n${runtimeOutput}`;
      } catch (error) {
        output.textContent =
          `Frontend:\n${frontend}\n\nRuntime:\n` +
          "Status: static WASM mode (no local /api/run backend)\n" +
          "To execute JIT output locally, run: cd tools/playground && npm run serve\n\n" +
          String(error);
      }
    };

    runButton.addEventListener("click", run);
    source.addEventListener("keydown", (event) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        event.preventDefault();
        run().catch((error) => {
          output.textContent = `run failed: ${String(error)}`;
        });
      }
    });

    output.textContent =
      "WASM playground loaded. Press Run or Cmd/Ctrl+Enter to validate.";
  } catch (err) {
    output.textContent =
      "Failed to load WASM module.\n\n" + String(err);
  }
}

loadPlayground();
