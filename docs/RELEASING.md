# Releasing

Pushing a tag like `v0.2.0` builds the APK, runs the tests, and attaches the APK to a GitHub
release as `Lounge-0.2.0.apk` with a `SHA256SUMS` file. TVs running Lounge pick it up within
half a day.

A TV never goes back a version, so a release that turns out bad is not withdrawn but followed:
mark it a pre-release so that no more TVs take it (`gh release edit v0.2.0 --prerelease`),
then release a higher version with the fix. A TV that had already found the release may still
install it, until it next looks, which it does twice a day.

Beside the APK go its baseline profiles: `Lounge-0.2.0.api28.dm` for Android 9 to 11 and
`Lounge-0.2.0.api31.dm` for Android 12 and later, both listed in `SHA256SUMS`. A TV installs the
one for its Android with the APK, and Android then compiles Lounge as part of the install instead
of leaving it to the next night. The profiles are built from
`android/app/src/main/baseline-prof.txt`; when the home screen's code has changed a good deal,
record that file again with `tools/baseline-profile.sh <adb serial>` before tagging, on a device
with Android 13 or later. The script installs the profile build, `tv.lounge.launcher.profile`,
which is an app of its own with its own data: go through its setup steps on the device once
before recording, or the recording is of the setup steps and not of the home screen.

The release also carries `NOTICES.txt`: the crates, the Android libraries and the phone page's
packages that are built into the APK, each with its licence, and the licence texts.
`tools/notices.py` writes it from what the build resolved, and the phone's More page links to it.

Every release has its notes in `android/app/src/main/assets/whatsnew/<version>.md`, written
before the version is raised. The app carries the file, and Settings, What's new shows it on the
TV; the release's page on GitHub is published from the same file. Its first line dates it, as
`<!-- released 2026-12-01 -->`. Under that come a sentence on what the release is about, then
`## What's new` and `## What's fixed`, each a run of paragraphs that open on a few bold words
ending in a full stop, which the TV shows as the paragraph's heading. Keep to headings,
paragraphs, lists, bold and `code`: a TV cannot follow a link, so say where a thing is instead
of linking to it. Under What's fixed goes only what was wrong in the release before. The
notes are in English.

The release stops before it builds unless:

- the notes for the version are there;
- the tag matches `versionName` in `android/app/build.gradle.kts` and the `version` in
  `core/Cargo.toml` and `plugins/Cargo.toml`, and `versionCode` is higher than at the previous
  tag;
- the repository has the app's signing key as `LOUNGE_KEYSTORE_BASE64` (the keystore, base64
  encoded), with `LOUNGE_KEYSTORE_PASSWORD`, `LOUNGE_KEY_ALIAS` and `LOUNGE_KEY_PASSWORD`;
- the repository has the plugin publisher key as `LOUNGE_PUBLISHER_KEY`, the contents of
  `~/.config/lounge/publisher.key`.

Without the keys, a debug-signed APK would not install over a signed one, and the built-in
plugins would carry a key made on the spot, which every TV would then pin instead of yours.
Store the publisher key with:

```sh
gh secret set LOUNGE_PUBLISHER_KEY < ~/.config/lounge/publisher.key
```
