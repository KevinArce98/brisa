# Packaging and signing

Brisa reaches users through three package managers besides the GitHub releases:

| Manager | Where the manifest lives | How users install |
| --- | --- | --- |
| Homebrew (macOS) | [`Casks/brisa.rb`](../Casks/brisa.rb), in this repository, which works as a tap | `brew tap kevinarce98/brisa https://github.com/KevinArce98/brisa`, `brew trust --cask kevinarce98/brisa/brisa`, then `brew install --cask kevinarce98/brisa/brisa` |
| Scoop (Windows) | [`bucket/brisa.json`](../bucket/brisa.json), in this repository, which works as a bucket | `scoop bucket add brisa https://github.com/KevinArce98/brisa` then `scoop install brisa/brisa` |
| winget (Windows) | [`packaging/winget`](winget), copied into [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) | `winget install KevinArias.Brisa` |

`brew audit --cask --strict --new` passes except for the notability rule. The official Homebrew cask list and Scoop's Extras bucket only take projects with enough GitHub stars or forks, so Brisa keeps its own tap and bucket in this repository until it qualifies. Moving later only means copying the same file into those repositories.

## After each release

Package managers only get final releases. Once the GitHub release is published with its DMG and Windows zip:

1. Run `terminal/scripts/update-packages.sh <version>`. It reads the SHA-256 digests GitHub computed for the published files and rewrites the cask, the Scoop manifest and the winget manifests. It refuses drafts and pre-releases.
2. Merge the change into `main`. Homebrew and Scoop users get the new version on their next `brew update` or `scoop update`. Brisa also updates itself, so the cask says `auto_updates true`.
3. Send the winget manifests to winget-pkgs. With [wingetcreate](https://github.com/microsoft/winget-create) on Windows: `wingetcreate submit --token <GitHub token> packaging/winget`. With [Komac](https://github.com/russellbanks/Komac) on any system: `komac submit packaging/winget`. The first submission creates the package; later ones only add a version. A winget bot validates the zip and a moderator merges the pull request, usually within a few days.

winget installs the zip as a portable app: it extracts it under `%LOCALAPPDATA%\Microsoft\WinGet\Packages` and adds `brisa` to the PATH, but it does not create a Start menu entry. Scoop creates one.

## Windows code signing (SignPath Foundation)

SignPath Foundation signs open-source projects for free with its own certificate, which SmartScreen trusts. The certificate names "SignPath Foundation", not the author. The Terminal workflow already has the steps; they stay off until the repository variable `SIGNPATH_ORGANIZATION_ID` exists.

Status: SignPath Foundation turned down Brisa's application on December 18, 2026 because the project does not yet have enough public visibility (stars, forks, contributors, outside articles or discussions), and invited a new application later. The Windows build ships unsigned until then. The same steps also work with a paid SignPath subscription.

### What the project has to meet

- An OSI license (GPL-3.0-only), no proprietary code, actively maintained, and already released in the form to sign (the Windows zip).
- Only binaries built from this repository get signed. brisa.exe is the only one; the zip has no third-party executables.
- Every build to sign runs on GitHub-hosted runners, and each signing request needs a manual approval in SignPath.
- Everyone with access to SignPath or the repository uses multi-factor authentication.
- No hacking tools, no undisclosed system changes, and a way to remove anything an installer adds. Brisa's zip installs nothing.
- A code signing policy on the project's home page, with the text below.

### Steps

1. Apply at <https://signpath.org/apply>. Point to this repository, the releases page and the website.
2. Once accepted, publish the code signing policy below in the README and on the website's download section.
3. In SignPath, create the project with the slug `brisa`, a signing policy with the slug `release-signing`, and paste [`signpath/artifact-configuration.xml`](signpath/artifact-configuration.xml) as its artifact configuration. It signs brisa.exe and requires the product name "Brisa" and the version being released in its version resource, which `build.rs` sets from `Cargo.toml`. SignPath validates the XML when you save it; if it rejects an attribute, fix it there and copy the result back here.
4. Install the SignPath GitHub App on the repository, create an API token for a user with submitter rights, and add:
   - the secret `SIGNPATH_API_TOKEN`;
   - the variable `SIGNPATH_ORGANIZATION_ID`;
   - optionally `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG` if the slugs differ from `brisa` and `release-signing`.
5. Push the release tag as usual. The Windows job builds brisa.exe, uploads it, waits up to an hour for the approval in SignPath, puts the signed brisa.exe in the zip and uploads the zip as the `brisa-Windows` artifact. Sign that zip with `sign-release.sh` and upload it to the release as before: the minisign signature has to cover the Authenticode-signed file.

### Code signing policy

Publish this once SignPath Foundation accepts the project:

> ## Code signing policy
>
> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
>
> - Committers and reviewers: [Kevin Arias](https://github.com/KevinArce98)
> - Approvers: [Kevin Arias](https://github.com/KevinArce98)
>
> Only brisa.exe, built from this repository by GitHub Actions, is signed. Contributions from anyone else are reviewed before they are merged.
>
> ### Privacy
>
> This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The one exception is the update check: once a day Brisa asks the GitHub API for the latest release, sending only its version in the User-Agent. Turn it off with `"check_for_updates": false` in config.json or in Settings > Behavior.
