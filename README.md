# Agent Lens

Agent Lens is a desktop app for people who use Claude Code or Codex to write code. It's being built so you can follow what they do across your projects and chat with them from one window. You can try the design today with sample data.

## VS Code extension: usage limits

The extension shows your Claude, Codex and Gemini limits in the sidebar. It works on Linux, Windows and macOS, in VS Code 1.101 or newer and in editors built on it, such as Cursor.

1. Download the `.vsix` file from the [latest release](https://github.com/salehshakib/agent-lens/releases/latest).
2. Open the Command Palette (`Ctrl+Shift+P`, or `Cmd+Shift+P` on macOS), run **Extensions: Install from VSIX...** and pick the file.
3. Run **Developer: Reload Window**, then open **Agent Lens** in the activity bar.

It reads the tools you are already signed in to, so there is nothing to configure. You only need the ones you use:

| Limits | Needs one of these, signed in |
| --- | --- |
| Claude | Claude Code CLI, or the Claude Code extension |
| Codex | Codex CLI, or the ChatGPT extension |
| Gemini | Antigravity CLI (`agy`) |

If your tools are installed inside WSL, a container or an SSH server, install the extension there instead of on your own computer.

To build the `.vsix` yourself, use Node.js 22:

```sh
npm ci
npx vsce package --no-dependencies
```

## Desktop app: setup on Windows

Use Windows 11 on a 64-bit Intel or AMD PC. There is no installer for the desktop app yet, so you'll build it from the source code. macOS and Linux support is planned.

1. Install [Visual Studio 2022 Build Tools](https://aka.ms/vs/17/release/vs_BuildTools.exe) and select **Desktop development with C++**, including the Windows SDK. Install [Git for Windows](https://git-scm.com/download/win) and [Rustup](https://rustup.rs/), then open a new PowerShell window and check Git.

   ```powershell
   git --version
   ```

2. Install the pinned Rust version and the tools used by the developer checks.

   ```powershell
   rustup toolchain install 1.99.1-x86_64-pc-windows-msvc --component clippy,rustfmt --no-self-update --no-update
   ```

3. Copy the source code to your PC and enter its folder.

   ```powershell
   git clone https://github.com/salehshakib/agent-lens.git
   cd agent-lens
   ```

4. Build the app. The first build downloads what it needs and may take a few minutes.

   ```powershell
   cargo build --locked
   ```

5. Open the app. You should see an Agent Lens window with a **New chat** view.

   ```powershell
   .\target\debug\agent-lens.exe
   ```

6. Close the app, then build and open the design preview. You should see the dark chat with sample projects and a sample conversation. You can try it without a Claude Code or Codex account.

   ```powershell
   cargo build --locked --features dev-fixtures
   .\target\debug\agent-lens.exe --scene rune-chat --theme dark
   ```

### If something goes wrong

- If the build can't find `link.exe`, check that the C++ workload and Windows SDK are installed in Visual Studio Installer.
- If Cargo can't download dependencies, check your connection to GitHub and crates.io. The first build needs internet access.
- If the app says command-line tooling requires `dev-fixtures`, rebuild with the command in step 6 before opening the preview.
- If the app says `Retained storage is inaccessible`, check that your Windows account can write to `%LOCALAPPDATA%\agent-lens\data`.

## Screenshots

These screenshots show the design preview with sample data.

![Dark chat with the project sidebar open](docs/evidence/r1u/preview-chat-dark-wide.png)

Dark chat with the project and conversation list on the left.

![Dark chat with the sidebar collapsed](docs/evidence/r1u/preview-chat-dark-wide-collapsed.png)

The same chat with the sidebar tucked away.

![Files Changed with a file list and a split diff](docs/evidence/r1u/rune-changes-dark-wide.png)

Files Changed shows the old and new lines side by side.

![Agent map showing a main agent and its helpers](docs/evidence/r1u/rune-agents-dark-wide.png)

The Agent map shows which agents worked together.

![Chat in the light theme](docs/evidence/r1u/rune-chat-light-wide.png)

Chat in the light theme.

## What works today

- The Windows desktop foundation is complete (R0). You can build and open the app.
- The design preview lets you explore sample chats, file changes, the Agent map, and usage.
- Work on reading Claude Code and Codex history has started (R1). The code can read approved local records, and the desktop views for real sessions are still in progress.
- A small VS Code extension (`src/`) shows your Claude and Codex 5-hour and weekly limits, and your Gemini weekly limit (from the Antigravity CLI), in the sidebar. The earlier, larger extension is archived at the `extension-final` tag.

## Coming next

- Finish browsing past and live Claude Code and Codex sessions (R1).
- Start and resume Claude Code chats and respond to permission requests (R2).
- Start, resume, and stop Codex runs from the app (R3).
- Ship a Windows installer, with macOS and Linux builds planned as part of desktop distribution (R4).

## For developers

Run the repository checks in PowerShell from the project folder after your first build.

```powershell
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/check-rust.ps1
```

See the [desktop plan](docs/plan/README.md). Agent Lens uses the [MIT license](LICENSE). See the [third-party notices](THIRD_PARTY_NOTICES.md) for Rune and IBM Plex Mono.
