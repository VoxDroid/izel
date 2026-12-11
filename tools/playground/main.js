const PRESETS = {
  hello: `draw std/io

forge main() -> int {
    println("Hello from Izel playground")
    give 0
}`,
  collections: `draw std/io
draw std::collections::*

forge main() -> int {
    let ~v = Vec::new()
    v.push(17)
    v.push(25)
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
  const source = document.getElementById("source");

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

      output.textContent += "\n\nRuntime:\nRunning native driver...";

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
          "To execute JIT output locally, run: npm run serve\n\n" +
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
      "WASM playground loaded. Press Run or Cmd/Ctrl+Enter for frontend + runtime execution.";
  } catch (err) {
    output.textContent =
      "WASM module not built yet. Run npm run build:wasm from tools/playground first.\n\n" +
      String(err);
  }
}

loadPlayground();
