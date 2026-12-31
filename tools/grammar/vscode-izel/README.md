# Izel Language Support for VS Code

Syntax highlighting, language configuration, and quick **Run / Test / REPL** commands for `.iz` files.

## Features
- Full TextMate syntax highlighting and bracket/comment configuration for Izel (`.iz`)
- Context-menu and Command Palette commands:
  - **Izel: Run Current File** (`izelc <file> --run`)
  - **Izel: Run Tests in Current File** (`izelc <file> --test`)
  - **Izel: Open Interactive REPL** (`izel repl`)
- Configurable `izel.lsp.enabled`, `izel.lsp.path`, and `izel.pm.path` settings

## Packaging & Publishing to the VS Code Marketplace
```bash
cd tools/grammar/vscode-izel
npm run package          # builds izel-language-support-0.106.0.vsix
code --install-extension izel-language-support-0.106.0.vsix
# Publish (requires Azure DevOps PAT for publisher 'voxdroid'):
npx @vscode/vsce publish
```
