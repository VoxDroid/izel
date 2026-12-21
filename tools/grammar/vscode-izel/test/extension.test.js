const assert = require('assert');
const Module = require('module');

const fakeTerminals = [];
const createdTerminals = [];
const warnings = [];
const registeredCommands = {};

const fakeVscode = {
    env: { shell: '/bin/bash' },
    workspace: {
        getConfiguration: () => ({ get: (_k, d) => d }),
        onDidChangeConfiguration: () => ({ dispose: () => {} }),
    },
    window: {
        get terminals() {
            return fakeTerminals;
        },
        createTerminal: (name) => {
            const t = { name, exitStatus: undefined, show: () => {}, sendText: () => {} };
            createdTerminals.push(t);
            fakeTerminals.push(t);
            return t;
        },
        showWarningMessage: (msg) => {
            warnings.push(msg);
        },
        activeTextEditor: null,
    },
    commands: {
        registerCommand: (id, cb) => {
            registeredCommands[id] = cb;
            return { dispose: () => {} };
        },
    },
};

const origLoad = Module._load;
Module._load = function (request, parent, isMain) {
    if (request === 'vscode') {
        return fakeVscode;
    }
    return origLoad.apply(this, arguments);
};

const ext = require('../extension');
assert.strictEqual(warnings.length, 0);

assert.strictEqual(ext.detectShellKind('linux', '/bin/bash'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\cmd.exe'), 'cmd');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Program Files\\Git\\bin\\bash.exe'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\wsl.exe'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe'), 'powershell');

assert.strictEqual(ext.toWslPath('C:\\Users\\Vox\\main.iz'), '/mnt/c/Users/Vox/main.iz');
assert.strictEqual(ext.toWslPath('/already/posix.iz'), '/already/posix.iz');

assert.strictEqual(
    ext.buildTerminalCommand("izelc", ["a b.iz", "--run"], "linux", "/bin/bash"),
    "'izelc' 'a b.iz' '--run'"
);
assert.strictEqual(
    ext.buildTerminalCommand("izelc", ["a b.iz", "--run"], "win32", "C:\\Windows\\System32\\cmd.exe"),
    '"izelc" "a b.iz" "--run"'
);
assert.strictEqual(
    ext.buildTerminalCommand("izelc", ["a'b.iz", "--run"], "win32", "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
    "& 'izelc' 'a''b.iz' '--run'"
);
assert.strictEqual(
    ext.buildTerminalCommand("izelc", ["C:\\Users\\Vox\\main.iz", "--run"], "win32", "C:\\Windows\\System32\\wsl.exe"),
    "'izelc' '/mnt/c/Users/Vox/main.iz' '--run'"
);

fakeTerminals.push({ name: 'Izel Run', exitStatus: { code: 0 } });
const fresh = ext.getOrCreateTerminal('Izel Run');
assert.strictEqual(createdTerminals.length, 1);
assert.strictEqual(ext.getOrCreateTerminal('Izel Run'), fresh);
assert.strictEqual(createdTerminals.length, 1);

assert.strictEqual(ext.validateRunnableDocument(null, 'running'), false);
assert.strictEqual(
    ext.validateRunnableDocument({ document: { languageId: 'rust', isUntitled: false, isDirty: false } }, 'running'),
    false
);
assert.strictEqual(
    ext.validateRunnableDocument({ document: { languageId: 'izel', isUntitled: true, isDirty: false } }, 'running'),
    false
);
assert.strictEqual(
    ext.validateRunnableDocument({ document: { languageId: 'izel', isUntitled: false, isDirty: true } }, 'running'),
    false
);
assert.strictEqual(
    ext.validateRunnableDocument({ document: { languageId: 'izel', isUntitled: false, isDirty: false } }, 'running'),
    true
);

const ctx = { subscriptions: [] };
ext.activate(ctx);
assert.ok(registeredCommands['izel.restartLsp']);
assert.ok(registeredCommands['izel.runFile']);
assert.ok(registeredCommands['izel.testFile']);
assert.ok(registeredCommands['izel.openRepl']);
Promise.all([ext.restartLanguageClient(), ext.restartLanguageClient()]).then(() => {
    return ext.deactivate();
}).then(() => {
    assert.strictEqual(
    ext.validateRunnableDocument({ document: { languageId: '', isUntitled: false, isDirty: false } }, 'running'),
    false
);
assert.strictEqual(
    ext.buildTerminalCommand('C:\\tools\\izel.exe', ['C:\\proj\\main.iz', '--run'], 'win32', 'C:\\Windows\\System32\\wsl.exe'),
    "'/mnt/c/tools/izel.exe' '/mnt/c/proj/main.iz' '--run'"
);
assert.strictEqual(
    ext.shellQuote('C:\\a"b%PATH%!x', 'win32', 'C:\\Windows\\System32\\cmd.exe'),
    '"C:\\a""b"^%"PATH"^%""^!"x"'
);
assert.strictEqual(
    ext.shellQuote('C:\\dir\\', 'win32', 'C:\\Windows\\System32\\cmd.exe'),
    '"C:\\dir\\\\"'
);
assert.strictEqual(
    ext.shellQuote('a\\"b\r\ncalc', 'win32', 'C:\\Windows\\System32\\cmd.exe'),
    '"a\\\\""b calc"'
);
assert.strictEqual(
    ext.shellQuote('foo\\%bar\\!baz', 'win32', 'C:\\Windows\\System32\\cmd.exe'),
    '"foo\\\\"^%"bar\\\\"^!"baz"'
);
assert.ok(ctx.subscriptions[0].dispose());
return ext.restartLanguageClient().then(() => {
    console.log('vscode-izel extension tests passed');
});
}).catch((err) => {
    console.error(err);
    process.exitCode = 1;
});
