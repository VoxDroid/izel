# Pending CI & Release Workflow Updates (`v0.2.0`)

The following `.github/workflows/` updates were prepared for `v0.2.0` but require the `workflow` OAuth scope to push to GitHub:

1. **Multi-platform release packaging (`.github/workflows/release.yml`)**:
   - Builds `izelc` (`izel_driver`) and `izel` (`izel_pm`) across `linux-x86_64`, `macos-aarch64`, and `windows-x86_64`.
   - Packages `.tar.gz` / `.zip` archives with per-artifact `.sha256` files and a combined `SHA256SUMS.txt`.
   - Attaches all release archives and checksums to GitHub Releases on `v*` tags via `softprops/action-gh-release@v2`.
2. **Node 24 action runtime opt-in (`.github/workflows/ci.yml`, `nightly.yml`, `release.yml`)**:
   - Sets `FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true` to address Node.js 20 deprecation warnings.

## Patch to Apply

Save the diff below (e.g., `workflows.patch`) and run `git apply workflows.patch`:

```diff
diff --git a/.github/workflows/ci.yml b/.github/workflows/ci.yml
index 74f1dfb..b30c93e 100644
--- a/.github/workflows/ci.yml
+++ b/.github/workflows/ci.yml
@@ -8,6 +8,7 @@ on:
 
 env:
   CARGO_TERM_COLOR: always
+  FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true
   LLVM_SYS_170_PREFIX: /usr/lib/llvm-17
   IZEL_NEAR_COVERAGE: 95
   IZEL_MIN_COVERAGE: 100
diff --git a/.github/workflows/nightly.yml b/.github/workflows/nightly.yml
index 6f638e1..ad5e8a6 100644
--- a/.github/workflows/nightly.yml
+++ b/.github/workflows/nightly.yml
@@ -5,6 +5,7 @@ on:
 
 env:
   CARGO_TERM_COLOR: always
+  FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true
   LLVM_SYS_170_PREFIX: /usr/lib/llvm-17
 
 jobs:
diff --git a/.github/workflows/release.yml b/.github/workflows/release.yml
index bdfc9fa..141e817 100644
--- a/.github/workflows/release.yml
+++ b/.github/workflows/release.yml
@@ -6,21 +6,60 @@ on:
       - "v*"
   workflow_dispatch:
 
+permissions:
+  contents: write
+
 env:
   CARGO_TERM_COLOR: always
-  LLVM_SYS_170_PREFIX: /usr/lib/llvm-17
+  FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true
 
 jobs:
   build-release-artifacts:
-    runs-on: ubuntu-latest
+    strategy:
+      fail-fast: false
+      matrix:
+        include:
+          - os: ubuntu-latest
+            target: linux-x86_64
+            archive: tar.gz
+          - os: macos-latest
+            target: macos-aarch64
+            archive: tar.gz
+          - os: windows-latest
+            target: windows-x86_64
+            archive: zip
+    runs-on: ${{ matrix.os }}
     steps:
       - name: Checkout
         uses: actions/checkout@v4
 
-      - name: Install LLVM 17
+      - name: Install LLVM 17 (Linux)
+        if: runner.os == 'Linux'
         run: |
           sudo apt-get update
           sudo apt-get install -y llvm-17-dev clang-17 libpolly-17-dev
+          echo "LLVM_SYS_170_PREFIX=/usr/lib/llvm-17" >> "$GITHUB_ENV"
+
+      - name: Install LLVM 17 (macOS)
+        if: runner.os == 'macOS'
+        run: |
+          brew install llvm@17
+          echo "LLVM_SYS_170_PREFIX=$(brew --prefix llvm@17)" >> "$GITHUB_ENV"
+          echo "$(brew --prefix llvm@17)/bin" >> "$GITHUB_PATH"
+
+      - name: Install LLVM 17 (Windows)
+        if: runner.os == 'Windows'
+        uses: KyleMayes/install-llvm-action@v2
+        with:
+          version: "17.0"
+          directory: C:\llvm-17
+        continue-on-error: false
+
+      - name: Configure LLVM env (Windows)
+        if: runner.os == 'Windows'
+        shell: pwsh
+        run: |
+          "LLVM_SYS_170_PREFIX=C:\llvm-17" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
 
       - name: Setup Rust toolchain
         uses: dtolnay/rust-toolchain@stable
@@ -29,10 +68,68 @@ jobs:
         uses: Swatinem/rust-cache@v2
 
       - name: Build release binaries
-        run: cargo build --workspace --release
+        run: cargo build --release -p izel_driver -p izel_pm
+
+      - name: Package release archive (Unix)
+        if: runner.os != 'Windows'
+        shell: bash
+        run: |
+          set -euo pipefail
+          STAGE="izel-${{ matrix.target }}"
+          mkdir -p "dist/${STAGE}/bin"
+          cp target/release/izelc "dist/${STAGE}/bin/"
+          cp target/release/izel "dist/${STAGE}/bin/"
+          cp README.md CHANGELOG.md LICENSE "dist/${STAGE}/" 2>/dev/null || cp README.md CHANGELOG.md "dist/${STAGE}/"
+          tar -C dist -czf "dist/${STAGE}.tar.gz" "${STAGE}"
+          (cd dist && shasum -a 256 "${STAGE}.tar.gz" > "${STAGE}.tar.gz.sha256")
 
-      - name: Upload izelc binary artifact
+      - name: Package release archive (Windows)
+        if: runner.os == 'Windows'
+        shell: pwsh
+        run: |
+          $stage = "izel-${{ matrix.target }}"
+          New-Item -ItemType Directory -Force -Path "dist\$stage\bin" | Out-Null
+          Copy-Item "target\release\izelc.exe" "dist\$stage\bin\"
+          Copy-Item "target\release\izel.exe" "dist\$stage\bin\"
+          Copy-Item "README.md", "CHANGELOG.md" "dist\$stage\"
+          Compress-Archive -Path "dist\$stage" -DestinationPath "dist\$stage.zip" -Force
+          $hash = (Get-FileHash "dist\$stage.zip" -Algorithm SHA256).Hash.ToLower()
+          "$hash  $stage.zip" | Out-File -FilePath "dist\$stage.zip.sha256" -Encoding ascii
+
+      - name: Upload packaged release artifact
         uses: actions/upload-artifact@v4
         with:
-          name: izelc-linux-x86_64
-          path: target/release/izelc
+          name: izel-${{ matrix.target }}
+          path: |
+            dist/izel-${{ matrix.target }}.tar.gz
+            dist/izel-${{ matrix.target }}.tar.gz.sha256
+            dist/izel-${{ matrix.target }}.zip
+            dist/izel-${{ matrix.target }}.zip.sha256
+          if-no-files-found: ignore
+
+  publish-release:
+    needs: build-release-artifacts
+    if: startsWith(github.ref, 'refs/tags/v')
+    runs-on: ubuntu-latest
+    steps:
+      - name: Download all release artifacts
+        uses: actions/download-artifact@v4
+        with:
+          path: release-assets
+          merge-multiple: true
+
+      - name: Combine SHA-256 checksums
+        run: |
+          set -euo pipefail
+          cd release-assets
+          cat *.sha256 > SHA256SUMS.txt
+          ls -lh
+
+      - name: Attach artifacts to GitHub Release
+        uses: softprops/action-gh-release@v2
+        with:
+          files: |
+            release-assets/*.tar.gz
+            release-assets/*.zip
+            release-assets/SHA256SUMS.txt
+          generate_release_notes: true
```
