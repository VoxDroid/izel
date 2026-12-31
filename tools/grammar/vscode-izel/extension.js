const vscode = require('vscode');
let LanguageClient = null;
let TransportKind = null;
let lspLoadError = null;
try {
    ({ LanguageClient, TransportKind } = require('vscode-languageclient/node'));
} catch (err) {
    LanguageClient = null;
    lspLoadError = err;
}

let client = null;
let restartChain = Promise.resolve();
let disposed = false;
let warnedMissingLsp = false;

function getCompilerCommand() {
    const config = vscode.workspace.getConfiguration('izel');
    return config.get('lsp.path', 'izelc');
}

function getPmCommand() {
    const config = vscode.workspace.getConfiguration('izel');
    return config.get('pm.path', 'izel');
}

function isWslShell(platform = process.platform, shellPath = vscode.env.shell) {
    if (platform !== 'win32') {
        return false;
    }
    const normalized = String(shellPath || '').toLowerCase().replace(/\\/g, '/');
    const base = normalized.split('/').pop() || '';
    return base === 'wsl.exe' || base === 'wsl';
}

function toWslPath(filePath) {
    const str = String(filePath);
    const match = /^([A-Za-z]):[\\/](.*)$/.exec(str);
    if (!match) {
        return str;
    }
    const drive = match[1].toLowerCase();
    const rest = match[2].replace(/\\/g, '/');
    return `/mnt/${drive}/${rest}`;
}

function detectShellKind(platform = process.platform, shellPath = vscode.env.shell) {
    if (platform !== 'win32') {
        return 'posix';
    }
    const normalized = String(shellPath || '').toLowerCase().replace(/\\/g, '/');
    const base = normalized.split('/').pop() || '';
    if (base === 'cmd.exe' || base === 'cmd') {
        return 'cmd';
    }
    if (
        base === 'bash.exe' ||
        base === 'bash' ||
        base === 'sh.exe' ||
        base === 'sh' ||
        base === 'zsh.exe' ||
        base === 'zsh' ||
        base === 'wsl.exe' ||
        base === 'wsl' ||
        base === 'fish.exe' ||
        base === 'fish' ||
        base === 'dash.exe' ||
        base === 'dash'
    ) {
        return 'posix';
    }
    return 'powershell';
}

function shellQuote(arg, platform = process.platform, shellPath = vscode.env.shell) {
    const str = String(arg).replace(/[\r\n]+/g, ' ');
    const kind = detectShellKind(platform, shellPath);
    if (kind === 'cmd') {
        const escaped = str
            .replace(/(\\*)"/g, '$1$1""')
            .replace(/(\\*)%/g, '$1$1"^%"')
            .replace(/(\\*)!/g, '$1$1"^!"')
            .replace(/(\\+)$/, '$1$1');
        return `"${escaped}"`;
    }
    if (kind === 'powershell') {
        return `'${str.replace(/'/g, "''")}'`;
    }
    return `'${str.replace(/'/g, "'\\''")}'`;
}

function buildTerminalCommand(executable, args, platform = process.platform, shellPath = vscode.env.shell) {
    const wsl = isWslShell(platform, shellPath);
    const resolvedExec = wsl ? toWslPath(executable) : executable;
    const resolvedArgs = wsl ? args.map((a) => toWslPath(a)) : args;
    const quotedExec = shellQuote(resolvedExec, platform, shellPath);
    const quotedArgs = resolvedArgs.map((a) => shellQuote(a, platform, shellPath)).join(' ');
    const body = quotedArgs ? `${quotedExec} ${quotedArgs}` : quotedExec;
    if (detectShellKind(platform, shellPath) === 'powershell') {
        return `& ${body}`;
    }
    return body;
}

function getOrCreateTerminal(name) {
    const existing = vscode.window.terminals.find((t) => t.name === name && !t.exitStatus);
    return existing || vscode.window.createTerminal(name);
}

function stopLanguageClient() {
    if (!client) {
        return Promise.resolve();
    }
    const current = client;
    client = null;
    return Promise.resolve(current.stop()).catch(() => undefined);
}

function startLanguageClient() {
    if (disposed) {
        return Promise.resolve();
    }
    const config = vscode.workspace.getConfiguration('izel');
    if (!config.get('lsp.enabled', true)) {
        return Promise.resolve();
    }
    if (!LanguageClient) {
        if (!warnedMissingLsp && lspLoadError) {
            warnedMissingLsp = true;
            vscode.window.showWarningMessage(
                `Izel LSP client unavailable (vscode-languageclient failed to load): ${lspLoadError.message}`
            );
        }
        return Promise.resolve();
    }

    const command = getCompilerCommand();
    const serverOptions = {
        run: { command, args: ['lsp'], transport: TransportKind.stdio },
        debug: { command, args: ['lsp'], transport: TransportKind.stdio },
    };
    const clientOptions = {
        documentSelector: [{ scheme: 'file', language: 'izel' }, { scheme: 'untitled', language: 'izel' }],
    };

    const instance = new LanguageClient(
        'izelLanguageServer',
        'Izel Language Server',
        serverOptions,
        clientOptions
    );
    client = instance;
    return Promise.resolve(instance.start()).catch((err) => {
        if (client === instance) {
            client = null;
        }
        vscode.window.showWarningMessage(
            `Izel Language Server failed to start (${command}): ${err && err.message ? err.message : err}`
        );
    });
}

function restartLanguageClient() {
    restartChain = restartChain
        .catch(() => undefined)
        .then(() => stopLanguageClient())
        .then(() => startLanguageClient());
    return restartChain;
}

function validateRunnableDocument(editor, actionLabel) {
    if (!editor) {
        return false;
    }
    if (editor.document.languageId !== 'izel') {
        vscode.window.showWarningMessage(`Open an Izel (.iz) file before ${actionLabel}.`);
        return false;
    }
    if (editor.document.isUntitled) {
        vscode.window.showWarningMessage(`Save the Izel file before ${actionLabel}.`);
        return false;
    }
    if (editor.document.isDirty) {
        vscode.window.showWarningMessage(`Save pending edits before ${actionLabel}.`);
        return false;
    }
    return true;
}

function activate(context) {
    disposed = false;
    restartChain = restartChain.catch(() => undefined).then(() => startLanguageClient());

    context.subscriptions.push({
        dispose: () => {
            disposed = true;
            restartChain = restartChain.catch(() => undefined).then(() => stopLanguageClient());
            return restartChain;
        },
    });

    const configWatcher = vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('izel.lsp.enabled') || e.affectsConfiguration('izel.lsp.path')) {
            restartLanguageClient();
        }
    });

    const restartLsp = vscode.commands.registerCommand('izel.restartLsp', () => restartLanguageClient());

    const runFile = vscode.commands.registerCommand('izel.runFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!validateRunnableDocument(editor, 'running')) {
            return;
        }
        const terminal = getOrCreateTerminal('Izel Run');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getCompilerCommand(), [editor.document.fileName, '--run']));
    });

    const testFile = vscode.commands.registerCommand('izel.testFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!validateRunnableDocument(editor, 'running tests')) {
            return;
        }
        const terminal = getOrCreateTerminal('Izel Test');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getCompilerCommand(), [editor.document.fileName, '--test']));
    });

    const openRepl = vscode.commands.registerCommand('izel.openRepl', () => {
        const terminal = getOrCreateTerminal('Izel REPL');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getPmCommand(), ['repl']));
    });

    context.subscriptions.push(configWatcher, restartLsp, runFile, testFile, openRepl);
}

function deactivate() {
    disposed = true;
    restartChain = restartChain.catch(() => undefined).then(() => stopLanguageClient());
    return restartChain;
}

module.exports = {
    activate,
    deactivate,
    detectShellKind,
    isWslShell,
    toWslPath,
    shellQuote,
    buildTerminalCommand,
    getOrCreateTerminal,
    validateRunnableDocument,
    restartLanguageClient,
};
