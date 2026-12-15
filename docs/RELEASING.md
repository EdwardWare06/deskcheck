# Releasing Deskcheck

Installers are built by GitHub Actions (`.github/workflows/release.yml`) when you publish a GitHub Release. Each release gets:

| File | For |
|---|---|
| `Deskcheck_X.Y.Z_universal.dmg` | macOS 12 or later, Apple Silicon and Intel |
| `Deskcheck_X.Y.Z_x64-setup.exe` | Windows 10/11 (the one to hand out) |
| `Deskcheck_X.Y.Z_x64_en-US.msi` | Windows, for IT departments that deploy MSIs |
| `Deskcheck_X.Y.Z_amd64.deb` | Ubuntu, Debian and other distributions that use `.deb` packages (x64) |
| `Deskcheck_X.Y.Z_amd64.AppImage` | Any other x64 Linux distribution |
| `Deskcheck_X.Y.Z_universal.app.tar.gz`, `*.sig`, `latest.json` | Automatic updates (see [App updates](#app-updates)); nobody downloads these by hand |

Nothing is code-signed yet, so people will see a warning on first launch. `docs/INSTALL.md` walks them through it.

## First push

The repository has no remote yet. Once there's a first commit:

1. On GitHub, create a new repository (**New repository**). Choose **Private**, and don't add a README, .gitignore or license, so the first push doesn't conflict.
2. Push:

   ```sh
   git remote add origin https://github.com/<you>/deskcheck.git
   git push -u origin main
   ```

To make an existing public repository private: **Settings → General → Danger Zone → Change repository visibility**.

A private repository's releases are private too: only people with access to the repository can download them. To hand an installer to someone without a GitHub account, either download it from the release and send it yourself (email, OneDrive, a USB stick), or make the repository public. Actions minutes on private repositories are limited on the free plan, and macOS and Windows minutes use up the allowance faster than Linux ones (check **Settings → Billing** if releases stop building). A release takes roughly 20–30 minutes on each of macOS and Windows, plus the test job.

## Cutting a release

1. **Bump the version** in all three places (the workflow refuses to build if the first two disagree with the tag):
   - `Cargo.toml`: `[workspace.package] version`
   - `apps/desktop/src-tauri/tauri.conf.json`: `version`
   - `apps/desktop/package.json`: `version` (not used for the build, but keep it in step)

   Then run `cargo check` so `Cargo.lock` picks up the new version, and commit:

   ```sh
   git commit -am "Release v0.2.0"
   git push
   ```

2. **Create the release.** On GitHub: **Releases → Draft a new release**.
   - **Choose a tag**: type `v0.2.0` (with the `v`, matching the version exactly) and pick **Create new tag on publish**, targeting `main`.
   - Title: `Deskcheck 0.2.0`. Notes: a few lines on what changed.
   - Click **Publish release**. (Saving as a draft doesn't start the build.)

   Or from a terminal: `gh release create v0.2.0 --title "Deskcheck 0.2.0" --notes "..."`.

3. **Watch the build** under the **Actions** tab (or `gh run watch`). The run has five jobs:
   - **Typecheck and test** (Windows): checks the updater signing secrets are set and the tag matches the version, runs `pnpm typecheck`, the frontend and update-feed tests, builds the frontend, runs `cargo test --workspace`. If it fails, nothing is built.
   - **macOS**, **Windows** and **Linux** run in parallel after it, about 15–25 minutes each the first time (less once the Rust cache is warm).
   - **Update feed** runs last and uploads `latest.json`, which is what tells installed copies about the new version. It needs macOS and Windows to have succeeded; if only Linux failed, the feed is still published without Linux.

4. **The installers appear on the release page** under **Assets** as each job finishes. Until they do, the release only shows the source code archives, so publish the release a little before you share the link, or share it once all the jobs are green.

### If something fails

- Fix it, commit, then move the tag to the new commit and rerun, without making a new release:

  ```sh
  git tag -f v0.2.0 && git push -f origin v0.2.0
  ```

  then **Actions → Release → Run workflow**, enter `v0.2.0`. A manual run uploads to the existing release and replaces files with the same name, including `latest.json`.
- A release workflow runs the copy of `release.yml` in the tagged commit, so changes to the workflow only take effect for tags made after them.

### Trying a build locally (Windows)

A release build signs its update files, so it needs the updater key (see below) in the environment:

```sh
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/deskcheck-updater.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/deskcheck-updater.key.password)"
CARGO_TARGET_DIR=target/dist pnpm --filter @deskcheck/desktop tauri build
```

Installers land in `target/dist/release/bundle/msi/` and `target/dist/release/bundle/nsis/`. A separate target dir keeps it from fighting a running `pnpm dev`. The macOS build can only be made on a Mac, and the Linux build on Linux (or both in CI).

## App updates

Installed copies check for a new version when they start, using Tauri's updater. If there is one, a small notice offers to download it, install it and restart (**Update** or **Later**). Both sides also have **Check for updates**: in the student settings menu, and under **Appearance** in the instructor sidebar.

Updates never interrupt an exam. Nothing is checked or shown while a student is in a live or practice exam (or has an interrupted exam waiting to be resumed), or while an instructor is hosting a session, previewing an exam or saving an edit. Debug builds (`pnpm dev`) don't check on their own.

**How it finds updates.** The app reads `https://github.com/EdwardWare06/deskcheck/releases/latest/download/latest.json` (set in `tauri.conf.json` under `plugins > updater`). GitHub serves that from the newest published release that isn't marked as a pre-release, so:

- a release is offered to users once its **Update feed** job has uploaded `latest.json`. Until then, the newest release has no feed and the app quietly finds nothing;
- a release marked **pre-release** is never offered, which is a way to try a build before everyone gets it;
- `latest.json` points each platform at its update file: the universal `.app.tar.gz` on macOS (for both Apple Silicon and Intel), the setup `.exe` on Windows (the `.msi` for copies installed from the `.msi`), the `.AppImage` on Linux (the `.deb` for copies installed from the `.deb`). `scripts/updater-manifest.mjs` writes it from the `.sig` files on the release.

**The signing key.** Update files are signed, and the app installs only updates signed by the key whose public half is in `tauri.conf.json` (`plugins > updater > pubkey`). This is separate from Apple and Windows code signing, and free. The private key and its password are kept outside the repository:

- `~/.tauri/deskcheck-updater.key` (on Windows, `C:\Users\<you>\.tauri\deskcheck-updater.key`)
- `~/.tauri/deskcheck-updater.key.password`

Back both up somewhere safe, such as a password manager. If the key is lost, copies already installed can't be updated any more: everyone would have to download and install the next version by hand, and the new public key would go in `tauri.conf.json`.

**Repository secrets.** The release workflow needs the key and its password as secrets, and its first job stops with an error if they're missing. Add them once, from Git Bash in the repository folder (this reads the files without printing them):

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/deskcheck-updater.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD < ~/.tauri/deskcheck-updater.key.password
```

Check with `gh secret list`. To make a new key (for example after a leak), run `pnpm --filter @deskcheck/desktop tauri signer generate -w ~/.tauri/deskcheck-updater.key` with a new password, put the contents of `deskcheck-updater.key.pub` in `tauri.conf.json`, and set both secrets again. Copies with the old public key can't verify updates signed with the new one, so they need one manual install.

The password file must hold the password alone, with no line break at the end: `gh secret set` drops a trailing line break, so a password that really ends in one never matches on GitHub. Writing it with `node -e "process.stdout.write(require('crypto').randomBytes(24).toString('hex'))" > ~/.tauri/deskcheck-updater.key.password` avoids that. The release workflow's first job tries the key, so a wrong password stops the release in a minute rather than after the builds.

**Private repositories.** The app downloads the feed and the update files without signing in to GitHub. While the repository is private, those downloads fail, so installed copies never see an update (the check fails quietly; **Check for updates** says it couldn't check). Updates start working once the repository is public. Until then, hand out new versions as before. Hosting the feed somewhere public (for example a separate public repository that only holds releases) would also work, but isn't set up.

## The relay (optional)

Builds take the relay address from the `DESKCHECK_RELAY_URL` repository
variable, plus an optional `DESKCHECK_RELAY_TOKEN` secret. Without them, the
app works on the local network only. To set them up after the relay is
running (see `docs/RELAY.md`):

```sh
gh variable set DESKCHECK_RELAY_URL --body "https://relay.example.edu"
gh secret set DESKCHECK_RELAY_TOKEN     # only if the relay was started with a token; paste it when asked
```

They take effect in the next release you publish.

## Code signing (not set up)

Unsigned builds work, but each person has to click past a warning the first time. Signing removes that.

**macOS: Apple Developer Program, $99/year.** It gives you a "Developer ID Application" certificate; the build signs with it and sends the app to Apple for notarization (automatic, a few minutes). Then the app opens like any other download, with no trip to System Settings. Without it, the app is ad-hoc signed (`"signingIdentity": "-"` in `tauri.conf.json`), which is the minimum for it to run on Apple Silicon at all, and people use **Privacy & Security → Open Anyway** once.

To turn it on: create the certificate in Xcode or on developer.apple.com, export it as a `.p12`, and add repository secrets (**Settings → Secrets and variables → Actions**):

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | the `.p12`, base64-encoded (`base64 -i cert.p12 \| pbcopy`) |
| `APPLE_CERTIFICATE_PASSWORD` | the password you set when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | your Apple Account email |
| `APPLE_PASSWORD` | an app-specific password from account.apple.com, not your real password |
| `APPLE_TEAM_ID` | the 10-character team ID from the developer account |

Then uncomment the matching lines in the macOS job's `env:` in `release.yml`. Don't uncomment them before the secrets exist: an empty value counts as set and breaks the build. Details: <https://v2.tauri.app/distribute/sign/macos/>.

**Windows: Azure Artifact Signing (formerly Trusted Signing),** a monthly subscription (the Basic tier has been around $10/month; check the current price) with an identity check. It's the cheapest way to get a certificate that SmartScreen trusts. Traditional OV/EV certificates from a certificate authority cost a few hundred dollars a year and now ship on a hardware token or cloud HSM. Without signing, Windows shows "Windows protected your PC" and people click **More info → Run anyway**; that warning fades for a given file as more people run it. Setup is in the comment in the Windows job of `release.yml` and at <https://v2.tauri.app/distribute/sign/windows/>.

For a single professor, unsigned with the instructions in `docs/INSTALL.md` is fine. Signing starts to matter when you hand the app to a whole class.

## Building without GitHub Actions

If Actions can't run (for example while the account has a billing hold), a release can still be put together by hand. Create the GitHub release as usual first.

**macOS** builds on [Codemagic](https://codemagic.io) from `codemagic.yaml` (personal accounts get 500 free macOS minutes a month; a universal build takes about 20).

1. Sign in to Codemagic with GitHub and add the `deskcheck` repository.
2. Under Environment variables, create a group named `deskcheck_release` with three secure variables: `TAURI_SIGNING_PRIVATE_KEY` (the contents of `~/.tauri/deskcheck-updater.key`), `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the contents of `~/.tauri/deskcheck-updater.key.password`), and `GH_TOKEN`, a fine-grained GitHub token with **Contents: Read and write** on this repository only.
3. Start a build of the **macOS release** workflow on `main`. It uploads the `.dmg`, `.app.tar.gz` and `.sig` to release `v<version>`.

**Windows** builds on any Windows computer with the repository's toolchain:

```sh
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/deskcheck-updater.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/deskcheck-updater.key.password)"
pnpm --filter @deskcheck/desktop tauri build --bundles msi,nsis
gh release upload vX.Y.Z target/release/bundle/msi/*.msi* target/release/bundle/nsis/*-setup.exe*
```

**The update feed** comes last, once the other files are on the release: download the `.sig` files into a folder and run `scripts/updater-manifest.mjs` (see the comment at its top), then upload the `latest.json` it writes. Platforms without files are simply left out of the feed.

**Without the updater key on hand.** The Codemagic workflow can do the signing and the feed. Use this when the key isn't on the computer that builds Windows or Linux.

1. Create the release as a **pre-release** (`gh release create vX.Y.Z --prerelease ...`). Installed copies ignore pre-releases, so they don't see it before it has a feed. Don't use a draft: the Codemagic token can't find draft releases.
2. Build Windows (above) and Linux (`tauri build --bundles deb,appimage` on Ubuntu 22.04, so the packages also run on newer distributions). Without the key, the build stops at signing after it writes the installers. Upload the `-setup.exe`, `.msi`, `.deb` and `.AppImage` files with no `.sig` files.
3. Start the Codemagic **macOS release** build. After the Mac files, it signs each Windows and Linux file that has no `.sig` yet, uploads the signatures, and writes and uploads `latest.json`. If the Mac files are already on the release, start **Sign Windows and Linux files, write update feed** instead: it does only the signing and the feed, in a few minutes.
4. Check `latest.json` on the release, then make it the latest release: `gh release edit vX.Y.Z --prerelease=false --latest`.
