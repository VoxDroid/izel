const vscode = require('vscode');
let LanguageClient;
let TransportKind;
try {
    ({ LanguageClient, TransportKind } = require('vscode-languageclient/node'));
} catch (err) {
    LanguageClient = null;
    vscode.window.showWarningMessage(
        `Izel LSP client unavailable (vscode-languageclient failed to load): ${err.message}`
    );
}

let client = null;

function getCompilerCommand() {
    const config = vscode.workspace.getConfiguration('izel');
    return config.get('lsp.path', 'izelc');
}

function getPmCommand() {
    const config = vscode.workspace.getConfiguration('izel');
    return config.get('pm.path', 'izel');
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
    const str = String(arg);
    const kind = detectShellKind(platform, shellPath);
    if (kind === 'cmd') {
        return `"${str.replace(/"/g, '""')}"`;
    }
    if (kind === 'powershell') {
        return `'${str.replace(/'/g, "''")}'`;
    }
    return `'${str.replace(/'/g, "'\\''")}'`;
}

function buildTerminalCommand(executable, args, platform = process.platform, shellPath = vscode.env.shell) {
    const quotedExec = shellQuote(executable, platform, shellPath);
    const quotedArgs = args.map((a) => shellQuote(a, platform, shellPath)).join(' ');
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
    const config = vscode.workspace.getConfiguration('izel');
    if (!config.get('lsp.enabled', true) || !LanguageClient) {
        return;
    }

    const command = getCompilerCommand();
    const serverOptions = {
        run: { command, args: ['lsp'], transport: TransportKind.stdio },
        debug: { command, args: ['lsp'], transport: TransportKind.stdio },
    };
    const clientOptions = {
        documentSelector: [{ scheme: 'file', language: 'izel' }],
    };

    const instance = new LanguageClient(
        'izelLanguageServer',
        'Izel Language Server',
        serverOptions,
        clientOptions
    );
    client = instance;
    Promise.resolve(instance.start()).catch((err) => {
        if (client === instance) {
            client = null;
        }
        vscode.window.showWarningMessage(
            `Izel Language Server failed to start (${command}): ${err && err.message ? err.message : err}`
        );
    });
}

function restartLanguageClient() {
    return stopLanguageClient().then(() => {
        startLanguageClient();
    });
}

function activate(context) {
    startLanguageClient();

    context.subscriptions.push({
        dispose: () => stopLanguageClient(),
    });

    const configWatcher = vscode.workspace.onDidChangeConfiguration((e) => {
        if (e.affectsConfiguration('izel.lsp.enabled') || e.affectsConfiguration('izel.lsp.path')) {
            restartLanguageClient();
        }
    });

    const restartLsp = vscode.commands.registerCommand('izel.restartLsp', () => restartLanguageClient());

    const runFile = vscode.commands.registerCommand('izel.runFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
            return;
        }
        if (editor.document.isUntitled) {
            vscode.window.showWarningMessage('Save the Izel file before running.');
            return;
        }
        const terminal = getOrCreateTerminal('Izel Run');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getCompilerCommand(), [editor.document.fileName, '--run']));
    });

    const testFile = vscode.commands.registerCommand('izel.testFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
            return;
        }
        if (editor.document.isUntitled) {
            vscode.window.showWarningMessage('Save the Izel file before running tests.');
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
    return stopLanguageClient();
}

module.exports = {
    activate,
    deactivate,
    detectShellKind,
    shellQuote,
    buildTerminalCommand,
    getOrCreateTerminal,
};
