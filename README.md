<p align="center">
  <a href="https://hgm.com.tr/stage-tower/">
    <img src="https://hgm.com.tr/stage-tower/assets/social/en.png?v=8c17b1db" alt="Stage Tower — Test your branches together.">
  </a>
</p>

<p align="center">
  <a href="https://hgm.com.tr/stage-tower/">Stage Tower website</a> &ensp;
  <a href="https://hgm.com.tr/stage-tower/tr/">Türkçe</a> &ensp;
  <a href="#open-the-app">Download&nbsp;for&nbsp;Mac</a>
</p>

<p align="center">
  Stage Tower is a macOS app for deploying selected Git branches to a staging or test server over SSH. Choose a base branch, set the merge order and review the changes before running your update script.
</p>

<p align="center">
  <img src="https://hgm.com.tr/stage-tower/assets/branches.webp?v=9ea81772" alt="Stage Tower preparing to merge feature/discounts and fix/cart-total into staging, starting from origin/main.">
</p>

<p align="center">
  <a href="tests/lab/README.md">Disposable test setup</a>
</p>

<h2 align="center">Open the app</h2>

Download the [Apple Silicon DMG](https://github.com/hgmlabs/stage-tower/releases/download/v0.1.2/Stage-Tower-0.1.2-macos-arm64.dmg). Open it and drag **Stage Tower.app** into **Applications**. Eject the disk image, then open Stage Tower from Applications.

You can also extract the [ZIP archive](https://github.com/hgmlabs/stage-tower/releases/download/v0.1.2/Stage-Tower-0.1.2-macos-arm64.zip) and open **Stage Tower.app**. Both downloads have a SHA-256 checksum in `SHA256SUMS` on the [release page](https://github.com/hgmlabs/stage-tower/releases/tag/v0.1.2).

Stage Tower 0.1.2 requires an Apple Silicon Mac running macOS 13 or later. The app and DMG use Developer ID signing and Apple notarization. To update an existing installation, select **Updates** in the sidebar.

> [!WARNING]
> **Use a dedicated test checkout first.** The app updates files in place. A reader can see intermediate changes. A reset can discard edits and remove commits from the local target. The app cannot restore discarded edits or undo script effects.

<h2 align="center">Check for app updates</h2>

The installed version appears at the bottom of the sidebar. In version 0.1.2, select **Updates** to check for a newer release.

Builds from `trunk` check [public GitHub releases](https://github.com/hgmlabs/stage-tower/releases) at startup and every 30 minutes. The **Updates** label and download icon appear when a newer version is available. You can also select the version number to check manually.

You can check for updates without a GitHub account or GitHub CLI. Keep the app in a folder you can write to.

1. Finish any deployment. Close the terminal and disconnect from SSH.
2. Select **Updates**. Check the installed version and the new version.
3. Select **Later** to keep using the current app. Select **Install and restart** to update now.

The app checks the release again. It verifies the signature and the signed version before replacing the app. If the download, signature or version check fails, the app keeps the current version. Settings and history stay in the application data directory. To recover from an interrupted installation, extract the verified zip of the same version.

<h2 align="center">Prepare the server</h2>

- Use a trusted Linux host with an SSH account that can run fixed, noninteractive operations. The test host used Ubuntu 24.04, Git 2.43 and Python 3.12.3. Provide `git` and `python3` (3.10 or later) on its noninteractive `PATH`. Avoid shell startup output. The app sends the worker for each request. It installs no server daemon.
- Use a complete, writable Git clone with an initial commit and an `origin` remote. Configure the account's Git author name and email. Use a trusted Git configuration, repository and scripts. Do not let other processes change the checkout or its Git directory during a run.
- Give the **server account** noninteractive read access to the remote. For SSH origins, configure its own key and trusted Git host. For HTTPS, use a trusted credential helper. Embedded passwords and query strings are unsupported. An absolute local path works for a test origin. No Mac agent is forwarded.
- Use a full working tree. Resolve any existing Git operation first. Avoid partial or shallow clones, sparse checkouts, submodules, nested repositories, special files and `skip-worktree` or `assume-unchanged` entries. The target must be free in other worktrees.
- Keep the server account's private `~/.local/state/deploy-tower` directory outside the checkout. The account must own it. Do not use symlinks for its ancestors under the home directory. Allow a directory lock on the shared Git directory. The private folder and ordinary untracked files must share a filesystem.
- Choose one trusted, readable executable by its absolute server path. Prefer a script outside the checkout, such as `/opt/ops/update-shop`. It runs from the selected root without arguments, terminal input or interactive privilege prompts. It must preserve the active branch, refs, index and Git status. Include a service check if your workflow needs one.

<h2 align="center">Save and test SSH connections</h2>

Stage Tower opens on **Servers**. It uses native authentication dialogs, an optional terminal and a separate deployment progress view.

<p align="center">
  <img src="https://hgm.com.tr/stage-tower/assets/servers.webp?v=d656977c" alt="The Servers screen groups sample SSH connections by project and shows tags for staging and test environments.">
</p>

Choose **Add project** and enter a name. The app groups older connections under **Existing servers**. You can rename a project. Move or remove its servers before you remove the project.

1. Choose **Add server** in the project. Enter a name, host or IP address, port, username and authentication method. Separate optional tags with commas.
2. Use **Password** or **Private key** for common logins. Choose **Advanced** to select another method, including **Automatic**. Select any required files on the Mac. Set the connection timeout between 5 and 300 seconds.
3. In **Add server** or **Edit server**, choose **Test connection** to check the current settings without saving. The test closes its SSH session and shows the result in the dialog.
4. Compare each new SHA-256 host fingerprint with a trusted copy from the administrator. Confirm only matching fingerprints. A changed key blocks the connection. Ask the administrator to verify a rotation before changing trust.
5. Choose **Save server**. Saving keeps the server disconnected. You can save several accounts on different ports.
6. Click the server row to connect. You can also focus the row and press Enter. **Edit** and **Remove** open separate dialogs.
7. **Disconnect** or returning to **Servers** ends the session. On reconnect, Stage Tower reopens the last selected folder for that SSH profile and working user, then fetches current branches. If the folder moved or you lost access, choose another folder.

Use the project filter and search box together. Select one or more tags to show servers that match **all** selected tags. Choose **Clear filters** to restore the list. To move a server or change its tags, choose **Edit**. Moving a server keeps its saved credential.

<div align="center">

| Method | What to prepare |
|:---|:---|
| Automatic | Allow system OpenSSH to negotiate. Select a local identity file if needed. |
| Password | Enter the SSH password when the native dialog opens. |
| Private key | Choose an owner-only OpenSSH or PEM key. Enter its passphrase on request. |
| SSH agent | Use a running agent. Optionally select its socket and the intended public key. Unlock it before connecting. |
| SSH certificate | Choose the user certificate and matching private key. For agent use, load both the key and certificate. |
| Keyboard-interactive | Answer each server challenge in order. Check the account and host on each prompt. |
| Multiple factors | Add two to six factors in server order. Use distinct keys, a password or a keyboard-interactive challenge. Complete any approval before the timeout. |
| FIDO2 security key | Choose the OpenSSH key handle. If system OpenSSH needs a provider, select a trusted library such as [sk-libfido2](https://formulae.brew.sh/formula/openssh-sk-provider). YubiKey touch, cancellation and removal passed. PIN tests remain open. |
| PKCS#11 smart card | Select a trusted provider library and insert the test card. Physical reader, PIN and removal tests remain open. |
| Kerberos (GSSAPI) | Obtain a valid ticket and use the matching server name. Credential delegation is off. |
| Host-based | Requires administrator-managed Mac host keys, system `ssh-keysign` policy and server trust. This login still needs a provisioned client test. |

</div>

**Remember on this Mac** is optional for explicit passwords and file passphrases. The app saves the credential to Keychain after login succeeds. It has no storage slot for a one-time code or a hardware PIN. Use **Edit** → **Forget saved credential** to revoke it. Removing a profile removes its app credential and local connection settings. The server and historical run entries remain.

For aliases, open **SSH alias and jump hosts**. Enter an exact alias and choose **Import from file…**.

Use a self-contained `Host` block with `User`. Supported fields include `HostName`, `Port`, one `IdentityFile` and `ProxyJump`. With `IdentityFile`, use `IdentitiesOnly yes` if you specify the policy. The importer rejects command directives in the chosen block, `Match` and `Include`.

Check the imported account and port before saving. Save each jump as a direct profile first. Arrange at most eight distinct hops in connection order. Each hop has its own login and trust check.

<h2 align="center">Switch the server user</h2>

1. Connect to the server. Choose **Switch user** next to **Disconnect**.
2. Enter the account name, for example `deploy` or `www-data`. Enter only the name.
3. Choose **Switch**. If `sudo` needs a password, check the host and account in the native Mac dialog. Enter the requested password there. Stage Tower does not save it.
4. Confirm **Working as** and check the new home folder. Choose a repository. Folder access, Git, private backups, server status and scripts now use that account.
5. To go back, choose **Switch user** and **Return to** your SSH username. You can also choose another permitted account.

The SSH login stays open. Each new switch uses the original login's permissions. A successful switch opens the selected user's last workspace, if available, and clears the merge sources and approval. A denied or canceled switch keeps the current user. Wait for any deployment to finish before switching. Reconnecting starts with the saved SSH login.

The server must already allow the login account to run the fixed Python worker as the chosen account via `/usr/bin/sudo` and `/usr/bin/python3`. This requires code execution rights as that user. Use a trusted deployment account with the required access. A policy limited to one maintenance script or a terminal-only login will not work.

The app uses `sudo -H -u` without an interactive shell. It does not load shell startup files or modify `sudo` policy. The target account needs its own Git access and a writable home for run records.

<h2 align="center">Use the server terminal</h2>

Choose **Open terminal** after connecting. The shell starts as the current server user in the selected repository or the user's home directory.

- Drag the bar above the terminal to adjust its height. Double-click the bar to toggle between half and full height. With the bar focused, use <kbd>↑</kbd> and <kbd>↓</kbd> or <kbd>Home</kbd> and <kbd>End</kbd>.
- Choose **Hide terminal** to make room for the workspace. **Show terminal** brings back the same shell at its previous height. Commands keep running while hidden, including when you visit **History**. The terminal stays in its own working directory when you browse elsewhere.
- Choose **Close terminal** to end the shell. Closing refreshes the selected repository. If its branch data changed, check the new listing and make your selections again. Disconnecting also ends the shell.

Opening a terminal cancels any previous deployment approval. Close it before switching users, reviewing or deploying changes, or recording a manual inspection. Stage Tower keeps the existing application identifier, Keychain service and server state paths so upgrades reuse saved connections and run history.

<h2 align="center">Inspect a branch</h2>

Select a folder to fetch its branches. Click a branch name under **Remote sources** or **Merge order** to list commits. In **Branches**, select a name or an ID under **Server local** or **Remote · origin**. Use **Server local** and **Origin** above the list to switch between versions. Choosing the base, target or an added source also loads its commits.

Each row shows the changed file count, lines added (+) and lines removed (−). A rename counts as one file. Binary files count toward the file total only.

<p align="center">
  <img src="https://hgm.com.tr/stage-tower/assets/commits.webp?v=991e2fd8" alt="Three commits on fix/cart-total with counts of changed files, additions and deletions.">
</p>

Open a commit to see its full ID, author, date and changed files. Choose a file on the left to compare its removed and added lines. A merge shows changes from its first parent. An initial commit shows additions. Close the diff to return to the list. Use **Older** or **Newer** for another page of 40 commits.

Inspection reads committed files. It leaves local edits and deployment choices in place. If a branch moves, refresh and select it again. The app does not save diffs in deployment history. Treat displayed source as private. Binary files have no text preview. A commit with over 2,000 files or a patch over 256 KiB or 4,000 lines can exceed the display limits.

<h2 align="center">Review and run</h2>

1. Browse the remote home folder. A branch symbol inside the folder icon marks a Git repository. Hover over the row to see whether it is a working folder or a bare repository. Choose a working folder for deployment. You can also enter an absolute path and choose **Go**.
2. Click **Select folder**. If you selected a subfolder, check the proposed root before accepting it.
3. The app fetches and prunes `origin` branches immediately. Compare **Server local** and **Remote · origin**. A failed fetch disables deployment.
4. Check **Remote base**. The app suggests the remote default when it is `main`, `master` or `trunk`. A manual choice is saved per server, working user and path. Choose **Use default** to clear it. If no suggestion is valid, choose a listed primary branch.
5. Select **Local target**. Stage Tower remembers the target and absolute update script path for each folder. A missing target requires another selection. Choose the merge sources again before each new review. A remote-only name creates a local branch. The base and target may have the same name.
6. Choose **+** beside each remote source. Drag its six-dot handle in **Merge order**. The top branch merges first. For keyboard access, focus the handle and press <kbd>↑</kbd>, <kbd>↓</kbd>, <kbd>Home</kbd> or <kbd>End</kbd>. The target, base and duplicate names cannot be added.
7. Enter the absolute path of the update script. Choose **Review changes**.
8. Check the server, origin, folder, local edits, previous target tip, replacement commit, lost commits, ordered source IDs and script. Cancel if anything is unexpected. Cancel leaves working files and local heads unchanged. A refresh can update remote-tracking refs.
9. Choose **Reset and deploy** once. Save the run ID. Check both Git and script results in **History**.

<p align="center">
  <img src="https://hgm.com.tr/stage-tower/assets/review.webp?v=c0f2be48" alt="The deployment review shows the Storefront server, the reset to origin/main, local files, merge order and update script.">
</p>

In the Storefront example, the base is `origin/main` and the target is `staging`. The app locks the shared Git directory and fetches again. If a reviewed input changed, refresh and review it again. The app checks for protected file and directory collisions before any reset. It moves ordinary untracked files to a private run folder and discards reviewed staged and tracked edits. It keeps ignored files in place.

The app resets or creates local `staging` at the reviewed commit from `origin/main`. It checks the active branch and exact commit before merging each source in order. It checks merge parents and ancestry. Already included sources count as skipped successes. After all checks pass, it runs the selected script once. It never pushes upstream.

Each new run starts at the reviewed base. If you omit a previously selected source, its unique changes can disappear. No automatic replay occurs.

<h2 align="center">Recover a run</h2>

<div align="center">

| Condition | Operator action |
|:---|:---|
| Authentication succeeds but fetch fails | Check the Git remote and the server account's credentials. Refresh branches after correction. |
| Input changed, lock held, or file collision | Keep the files intact. Check active runs and other worktrees. Resolve the reported condition and create a new review. |
| Cleanup stopped | Inspect the checkout and the run's private backup. Some untracked files might already have moved. Do not overwrite a new file when restoring an old one. |
| Merge conflict | Check the source and conflict paths in **History**. The app aborts only its own identified merge. Earlier merges can remain. Check the actual branch and tip. Resolve the source separately before another review. |
| Script failed or timed out | Check its exit, service, processes and server logs. Merged commits can remain. Check for partial external effects before another run. |
| Script changed Git state | Compare the recorded merged tip and final position. Inspect the index, branches and working files. Correct the script before a new review. |
| Unknown outcome | Follow the run ID procedure below. Do not start the script manually or repeat the deployment. |

</div>

<h3 align="center">Check an unknown outcome</h3>

1. Reconnect with the same saved profile, account, endpoint and route. If **History** shows a `sudo` user, switch to that user. Keep this profile until you resolve the run.
2. Open **History**. Expand the original run ID. Choose **Check server status**.
3. Compare the server record, lock, active marker, actual branch, commit and local changes. If locked, wait and check the same ID again.
4. If the server supplies a final result, confirm the service separately. Exit 0 only establishes successful script completion.
5. If the outcome remains unknown, have the operator inspect the checkout, server record, running processes and external side effects.
6. Only after that inspection, use **Record manual inspection** on an idle matching run. Confirm the exact ID. This permits a new review while preserving the unknown result. It cannot reverse an operation or declare success.

Server records live in `~/.local/state/deploy-tower/runs/<run-id>/status.json`. Ordinary untracked files move under the same run's `untracked/` directory with relative paths intact. A marker in `active/` identifies an unfinished operation. Never clear a marker or a Git lock to force a retry. The shared directory lock coordinates app runs. It cannot exclude arbitrary external writers.

The Mac stores profiles, trust pins, base choices and run summaries under `~/Library/Application Support/com.hgmlabs.deploy-tower` by default. Preserve run records during recovery.

The app retains no raw script output in history. It displays recognized status words from at most 16 KiB or 64 lines of script output. The view retains the latest 100 events.

Git commands time out after 45 seconds. The script limit is 15 minutes. A deployment request has a 20-minute desktop deadline. Loss of the final reply requires a run ID check.

<h2 align="center">Build and verify</h2>

Use macOS with Apple developer tools, system OpenSSH, Node.js and Rust. The tested build used Node 26.15.1, npm 11.21.3 and Rust 1.100.1. The Rust manifest declares a minimum of 1.90.

From the project directory, run the following commands.

<!-- Keep the desktop gutters outside the scrollable GitHub code block. -->
<div align="left">
  <picture>
    <source media="(min-width: 1280px)" srcset=".github/readme-gutter.svg" width="5" height="1">
    <img align="left" src=".github/readme-gutter.svg" width="0" height="0" alt="">
  </picture>
  <picture>
    <source media="(min-width: 1280px)" srcset=".github/readme-gutter.svg" width="5" height="1">
    <img align="right" src=".github/readme-gutter.svg" width="0" height="0" alt="">
  </picture>

```sh
npm ci
npm run prepare:ghostty
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
npm run tauri -- build --bundles app --ci
app="${CARGO_TARGET_DIR:-src-tauri/target}/release/bundle/macos/Stage Tower.app"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"
npm run plan
```

</div>

Use `npm run tauri -- dev` for development. Set `DEPLOY_TOWER_DATA_DIR` to a new private absolute directory for isolated tests.

Use the [test guide](tests/lab/README.md) for the ignored integration cases. Never aim them at a live checkout. Run `npm run plan` in a workspace that has a local copy of the implementation plan.

<h2 align="center">Sign a macOS release</h2>

The Release workflow uses a Developer ID Application certificate for distribution outside the Mac App Store. It signs the app with the hardened runtime and a secure timestamp, submits it to Apple and staples the accepted ticket. It then signs and notarizes the DMG. The ZIP and in-app update contain the stapled app. The updater also uses the project's existing Tauri signing key.

Set these [GitHub Actions repository secrets](https://github.com/hgmlabs/stage-tower/settings/secrets/actions).

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE_BASE64` | Base64 of the exported Developer ID Application identity (`.p12`, including its private key). On macOS, `base64 -i developer-id.p12 \| pbcopy` copies the value. |
| `APPLE_CERTIFICATE_PASSWORD` | The password used to export the P12. |
| `APPLE_API_KEY_ID` | The key ID of an App Store Connect team API key with access to notarization. |
| `APPLE_API_ISSUER_ID` | The issuer UUID shown with the team API key. |
| `APPLE_API_PRIVATE_KEY` | The complete text of the matching `AuthKey_….p8` file, including both header lines and the line breaks. |

To test the credentials, open [Actions → Release](https://github.com/hgmlabs/stage-tower/actions/workflows/release.yml), choose **Run workflow** and select **trunk**. Download the `stage-tower-release` artifact from the completed run. A manual run on trunk produces test downloads. A matching version tag on a commit from trunk enables publication after the signing, notarization, Gatekeeper and updater checks pass.

For certificate export and notarization details, see the [GitHub certificate guide](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications) and [Apple notarization guide](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow).
