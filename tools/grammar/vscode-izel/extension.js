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

function shellQuote(arg) {
    const str = String(arg);
    if (process.platform === 'win32') {
        return `'${str.replace(/'/g, "''")}'`;
    }
    return `'${str.replace(/'/g, "'\\''")}'`;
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
    client.start();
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
        const terminal = vscode.window.createTerminal('Izel Run');
        terminal.show();
        terminal.sendText(`${shellQuote(getCompilerCommand())} ${shellQuote(editor.document.fileName)} --run`);
    });

    const testFile = vscode.commands.registerCommand('izel.testFile', () => {
        const editor = vscode.window.activeTextEditor;
        if (!editor) {
            return;
        }
        const terminal = vscode.window.createTerminal('Izel Test');
        terminal.show();
        terminal.sendText(`${shellQuote(getCompilerCommand())} ${shellQuote(editor.document.fileName)} --test`);
    });

    const openRepl = vscode.commands.registerCommand('izel.openRepl', () => {
        const terminal = vscode.window.createTerminal('Izel REPL');
        terminal.show();
        terminal.sendText(`${shellQuote(getPmCommand())} repl`);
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

module.exports = { activate, deactivate };
