const assert = require('assert');
const Module = require('module');

const fakeTerminals = [];
const createdTerminals = [];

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
        showWarningMessage: () => {},
        activeTextEditor: null,
    },
    commands: {
        registerCommand: () => ({ dispose: () => {} }),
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

assert.strictEqual(ext.detectShellKind('linux', '/bin/bash'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\cmd.exe'), 'cmd');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Program Files\\Git\\bin\\bash.exe'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\wsl.exe'), 'posix');
assert.strictEqual(ext.detectShellKind('win32', 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe'), 'powershell');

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
    ext.buildTerminalCommand("izelc", ["a b.iz", "--run"], "win32", "C:\\Program Files\\Git\\bin\\bash.exe"),
    "'izelc' 'a b.iz' '--run'"
);

// Exited terminal must not be reused
fakeTerminals.push({ name: 'Izel Run', exitStatus: { code: 0 } });
const fresh = ext.getOrCreateTerminal('Izel Run');
assert.strictEqual(createdTerminals.length, 1);
assert.strictEqual(ext.getOrCreateTerminal('Izel Run'), fresh);
assert.strictEqual(createdTerminals.length, 1);

console.log('vscode-izel extension tests passed');
