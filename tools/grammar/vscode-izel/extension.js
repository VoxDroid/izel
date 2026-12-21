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

function isCmdShell() {
    if (process.platform !== 'win32') {
        return false;
    }
    const shell = String(vscode.env.shell || '').toLowerCase();
    return shell.endsWith('cmd.exe') || shell.endsWith('\\cmd');
}

function shellQuote(arg) {
    const str = String(arg);
    if (process.platform === 'win32') {
        if (isCmdShell()) {
            return `"${str.replace(/"/g, '""')}"`;
        }
        return `'${str.replace(/'/g, "''")}'`;
    }
    return `'${str.replace(/'/g, "'\\''")}'`;
}

function buildTerminalCommand(executable, args) {
    const quotedExec = shellQuote(executable);
    const quotedArgs = args.map((a) => shellQuote(a)).join(' ');
    const body = quotedArgs ? `${quotedExec} ${quotedArgs}` : quotedExec;
    if (process.platform === 'win32' && !isCmdShell()) {
        return `& ${body}`;
    }
    return body;
}

function getOrCreateTerminal(name) {
    const existing = vscode.window.terminals.find((t) => t.name === name);
    return existing || vscode.window.createTerminal(name);
}

function startLanguageClient(context) {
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

    client = new LanguageClient(
        'izelLanguageServer',
        'Izel Language Server',
        serverOptions,
        clientOptions
    );
    Promise.resolve(client.start()).catch((err) => {
        vscode.window.showWarningMessage(
            `Izel Language Server failed to start (${command}): ${err && err.message ? err.message : err}`
        );
    });
    context.subscriptions.push({
        dispose: () => {
            if (client) {
                return client.stop();
            }
            return undefined;
        },
    });
}

function activate(context) {
    startLanguageClient(context);

    const runFile = vscode.commands.registerCommand('izel.runFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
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
        const terminal = getOrCreateTerminal('Izel Test');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getCompilerCommand(), [editor.document.fileName, '--test']));
    });

    const openRepl = vscode.commands.registerCommand('izel.openRepl', () => {
        const terminal = getOrCreateTerminal('Izel REPL');
        terminal.show();
        terminal.sendText(buildTerminalCommand(getPmCommand(), ['repl']));
    });

    context.subscriptions.push(runFile, testFile, openRepl);
}

function deactivate() {
    if (client) {
        const current = client;
        client = null;
        return current.stop();
    }
    return undefined;
}

module.exports = { activate, deactivate, shellQuote, buildTerminalCommand };
