<picture>
  <source media="(prefers-color-scheme: dark)" srcset="res/proteodesk-banner-dark.svg">
  <img src="res/proteodesk-banner.svg" alt="ProteoDesk" width="360">
</picture>

# ProteoDesk

A remote desktop client for your own server. An administrator manages the devices from [ProteoDesk Server](https://github.com/tugayiltus/ProteoDesk-Server).

**There is no release yet.** Everything is built from source and tested on GitHub Actions. Do not use it in production.

## What it does

- Shows and controls the screen of another computer, transfers files, and connects directly or through your own relay
- Proves its device key to the server, so that another machine cannot answer in its name
- Takes over client options, a new ID and the order to end a session from the console, and reports the result
- Reports the start and end of connections, file transfers and refused access. It does not report the screen, typed text or the content of files
- Can be built for Windows with a [profile](tools/proteodesk/README.md): own name, server, key and settings
- On Windows, installs updates from its own management service, only with valid signatures

The Windows build is tested on GitHub Actions: installation, upgrade, going back, removal and update. Its packages have no signature. The additions were also tested on Linux arm64. The Linux packages and the projects for macOS, Android and iOS have not been built under the name ProteoDesk.

## Guides

- [Client deployment](docs/proteodesk/client/README.md): for administrators
- [User guide](docs/proteodesk/user/README.md): for people who connect to a computer
- [Windows client with a profile](tools/proteodesk/README.md): for builders

Found a security problem? Report it in private, see [the security policy](docs/SECURITY.md).

Use it only on computers whose owner agrees. Access without permission is not what it is made for.

## Build

The steps that build and test every version are in [the workflows](.github/workflows): [Rust tests](.github/workflows/proteodesk-verify.yml), [Flutter tests](.github/workflows/proteodesk-flutter.yml) and [Windows packages](.github/workflows/proteodesk-windows.yml). To build a Windows package on your own computer, follow [Windows client with a profile](tools/proteodesk/README.md).

## License

AGPL-3.0, see [LICENCE](LICENCE). ProteoDesk is a changed version of the [RustDesk client](https://github.com/rustdesk/rustdesk). It is an independent project, not made or supported by RustDesk. Some protocol, setting and driver names still come from there. The translated pages in `docs` still describe the original project.
