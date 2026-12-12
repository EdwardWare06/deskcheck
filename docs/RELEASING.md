# Releasing Deskcheck

Installers are built by GitHub Actions (`.github/workflows/release.yml`) when you publish a GitHub Release. Each release gets:

| File | For |
|---|---|
| `Deskcheck_X.Y.Z_universal.dmg` | macOS 12 or later, Apple Silicon and Intel |
| `Deskcheck_X.Y.Z_x64-setup.exe` | Windows 10/11 (the one to hand out) |
| `Deskcheck_X.Y.Z_x64_en-US.msi` | Windows, for IT departments that deploy MSIs |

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

3. **Watch the build** under the **Actions** tab (or `gh run watch`). The run has three jobs:
   - **Typecheck and test** (Windows): checks the tag matches the version, runs `pnpm typecheck`, builds the frontend, runs `cargo test --workspace`. If it fails, nothing is built.
   - **macOS** and **Windows** run in parallel after it, about 15–25 minutes each the first time (less once the Rust cache is warm).

4. **The installers appear on the release page** under **Assets** as each job finishes. Until they do, the release only shows the source code archives, so publish the release a little before you share the link, or share it once both jobs are green.

### If something fails

- Fix it, commit, then move the tag to the new commit and rerun, without making a new release:

  ```sh
  git tag -f v0.2.0 && git push -f origin v0.2.0
  ```

  then **Actions → Release → Run workflow**, enter `v0.2.0`. A manual run uploads to the existing release and replaces files with the same name.
- A release workflow runs the copy of `release.yml` in the tagged commit, so changes to the workflow only take effect for tags made after them.

### Trying a build locally (Windows)

```sh
CARGO_TARGET_DIR=target/dist pnpm --filter @deskcheck/desktop tauri build
```

Installers land in `target/dist/release/bundle/msi/` and `target/dist/release/bundle/nsis/`. A separate target dir keeps it from fighting a running `pnpm dev`. The macOS build can only be made on a Mac (or in CI).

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
