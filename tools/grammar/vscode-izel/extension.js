const vscode = require("vscode");
const { execFileSync } = require("child_process");

let outputChannel = null;

function resolveExecutable(settingKey, fallback) {
  const cfg = vscode.workspace.getConfiguration("izel");
  const configured = cfg.get(settingKey);
  if (configured && String(configured).trim().length > 0) {
    return String(configured).trim();
  }
  return fallback;
}

function getOrCreateTerminal(name) {
  const existing = vscode.window.terminals.find((t) => t.name === name);
  if (existing) {
    return existing;
  }
  return vscode.window.createTerminal({ name });
}

function quotePath(p) {
  return `"${String(p).replace(/"/g, '\\"')}"`;
}

function activate(context) {
  outputChannel = vscode.window.createOutputChannel("Izel");
  context.subscriptions.push(outputChannel);

  const runFileCmd = vscode.commands.registerCommand("izel.runFile", async () => {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== "izel") {
      vscode.window.showWarningMessage("Open an Izel (.iz) file to run.");
      return;
    }
    await editor.document.save();
    const compiler = resolveExecutable("compilerPath", "izelc");
    const term = getOrCreateTerminal("Izel Run");
    term.show(true);
    term.sendText(`${compiler} ${quotePath(editor.document.fileName)} --run`);
  });

  const testFileCmd = vscode.commands.registerCommand("izel.testFile", async () => {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== "izel") {
      vscode.window.showWarningMessage("Open an Izel (.iz) file to run tests.");
      return;
    }
    await editor.document.save();
    const compiler = resolveExecutable("compilerPath", "izelc");
    const term = getOrCreateTerminal("Izel Test");
    term.show(true);
    term.sendText(`${compiler} ${quotePath(editor.document.fileName)} --test`);
  });

  const openReplCmd = vscode.commands.registerCommand("izel.openRepl", () => {
    const pm = resolveExecutable("pmPath", "izel");
    const term = getOrCreateTerminal("Izel REPL");
    term.show(true);
    term.sendText(`${pm} repl`);
  });

  context.subscriptions.push(runFileCmd, testFileCmd, openReplCmd);

  // Check compiler availability for helpful onboarding diagnostics
  const compiler = resolveExecutable("compilerPath", "izelc");
  try {
    const ver = execFileSync(compiler, ["--version"], {
      encoding: "utf8",
      timeout: 3000,
    }).trim();
    outputChannel.appendLine(`Izel extension activated (${ver}).`);
  } catch (_) {
    outputChannel.appendLine(
      `Izel compiler '${compiler}' was not found on PATH. Install via install.sh / install.ps1 or configure 'izel.compilerPath'.`
    );
  }
}

function deactivate() {
  if (outputChannel) {
    outputChannel.dispose();
    outputChannel = null;
  }
}

module.exports = { activate, deactivate };
