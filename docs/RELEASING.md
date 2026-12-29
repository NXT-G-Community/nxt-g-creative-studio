# Making a Windows setup

The setup is made on Linux. It was last made on Ubuntu 24.04.

## How it works

The setup is the program itself. `NXT-G-Creative-Studio-<version>-Setup.exe` is a small starter without pages: it
unpacks the program and one package (`.nxp`, all files in one compressed stream) to a temporary folder and starts
`nxt-g-studio.exe --setup`. The program draws the window, copies the files for this Windows user, and registers
shortcuts, file types and the entry in "Installed apps". No administrator rights are needed. When something fails, the
previous state comes back. While files are exchanged the program does not start, and an exchange that was cut off, for
example by a power failure, is finished at the next start.

Copies with an address in `src-tauri/update-address.txt` look for a new version at start and every six hours. They
download the package, check its signature against `src-tauri/update-key.pub`, and replace the files when the user
restarts. When the new version does not start, the setup puts the one before back and does not offer that version again.
Settings, workspaces, logins and offline files are not touched.

## Once

1. Install Rust and the Debian or Ubuntu packages that the [README](../README.md#build-from-source) names, because the
   release tool is built for this computer. Step 2 needs Docker. Then install:

   ```bash
   sudo apt install g++-mingw-w64-x86-64-posix nsis python3
   ```

   ```bash
   rustup target add x86_64-pc-windows-gnu
   ```

2. Fetch the editor for "Work offline" into `penpot-frontend`. It becomes part of the setup:

   ```bash
   scripts/fetch-offline-frontend.sh
   ```

3. Build the release tool:

   ```bash
   cargo build --manifest-path src-tauri/Cargo.toml --release --example release
   ```

   Then make a key pair, but only for a version of your own. Whoever publishes this project itself puts the existing
   private key into `.keys/update.key` instead: a new one would replace `src-tauri/update-key.pub`, and installed copies
   would refuse every new version.

   ```bash
   mkdir -p .keys && src-tauri/target/release/examples/release new-key .keys/update.key src-tauri/update-key.pub
   ```

   Only the owner of the private key can publish a version that installed copies accept. **Keep a copy of
   `.keys/update.key` in a safe place, and never put it in the repository.** Without it, installed copies cannot be
   updated any more.

4. Write the address of the list, `https://…/windows-x64.json`, into `src-tauri/update-address.txt`. The package has to
   lie in the same folder. Without an address, copies do not look for new versions. A version from an own server should
   not put that address into the public source: `git update-index --skip-worktree src-tauri/update-address.txt` keeps it
   out of commits.

## Each time

1. Raise `version` in `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Use plain numbers only: everything after
   them, such as `-beta`, is ignored when versions are compared.
2. Build the programs:

   ```bash
   export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++-posix AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
   cargo build --manifest-path src-tauri/Cargo.toml --release --bins --target x86_64-pc-windows-gnu
   ```

3. Make the setup, the package and the signed list in `dist/windows-x64/`. The text after the folder is what users read
   about this version:

   ```bash
   scripts/package-windows.sh src-tauri/target/x86_64-pc-windows-gnu/release src-tauri/target/release/examples/release .keys/update.key dist/windows-x64 "What is new"
   ```

4. Try the setup on a Windows computer.
5. Copy the `.nxp` file to the folder that the address serves, and `windows-x64.json` after it.

## Before a setup is given to other people

It contains Penpot's editor, fonts, Microsoft's WebView2 loader and several hundred Rust packages. Their licences
require that notices and, for Penpot, the address of the source go along. `scripts/package-windows.sh` does not add them
yet.

## Good to know

- Programs linked by MinGW's GNU ld end with an access violation (`0xC0000005`) on Windows before they start, but not in
  Wine: the linker marks offsets of thread-local variables as addresses. `scripts/package-windows.sh` repairs both
  programs with `scripts/fix-mingw-relocations.py`. A build with Microsoft's tools does not need this.
- `Setup.exe /S` installs or updates without a window. `nxt-g-studio.exe --uninstall [/S]` removes the program;
  workspaces and offline files stay unless the window is told otherwise. The log of the setup is
  `%TEMP%\nxt-g-setup.log`.

