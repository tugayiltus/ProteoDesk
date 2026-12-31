# Tools for ProteoDesk

## Windows client with a profile

A profile gives a Windows client its own name, server, key and settings. It becomes part of the program at build time, so it cannot be changed later without a new build. A build without a profile behaves like the normal client.

A profile is a folder with `profile.json` and, if wanted, `logo.png` and `icon.ico`. An example is in `profiles/test`.

| Field | Needed | Value |
|---|---|---|
| `name` | yes | 3 to 32 letters, digits and dashes, not starting with ProteoDesk or RustDesk. Name of the program, the folder and the service |
| `server` | yes | Host of the ID server, with a port if needed |
| `key` | yes | Public key of the server (`id_ed25519.pub`) |
| `relay` | no | Host of the relay, with a port if needed |
| `api` | no | `https://` address of the management service |
| `connections` | no | `both` (default), `incoming` or `outgoing` |
| `defaults` | no | Settings that the user can change |
| `fixed` | no | Settings that the user cannot change |

Without `relay` or `api` the user can set these two. A fixed `enable-` setting also fixes `access-mode` to `custom`. A server in the name of the exe file has no effect in a build with a profile.

`client_profile.py` holds the list of the allowed settings. It refuses everything else, also passwords, private keys, folders and commands.

```sh
python3 tools/proteodesk/client_profile.py tools/proteodesk/profiles/test   # check a profile
python3 tools/proteodesk/test_client_profile.py                             # tests of the check
```

The workflow `proteodesk-windows.yml` builds the profile `test`, makes the packages and tests installation, upgrade, rollback and removal with `windows-package-test.ps1`. The packages have no signature, so Windows shows a warning. The workflow writes checksums, source commits and the signature status to its summary.

## Updates of the Windows client

`proteodesk/update` is a small program that checks the signatures of an update. It is installed next to the client. Set `PROTEODESK_UPDATE_ROOT` to the root of trust, a JSON file, before you build it. Without it, the program refuses every update.

`windows-update-test.ps1` tests an update of an installed client with keys that it makes itself, and `update_service.py` stands in for the management service.

## Go back to an older version

To go back to an older version, remove the installed one and install the older package. The installer refuses to replace a newer version directly. The device keeps its ID.

## Take over the identity of an earlier installation

ProteoDesk never reads the settings of RustDesk by itself. One command copies the identity and the settings of the same account on the same computer:

```
proteodesk --take-over-settings [NAME] [--replace]
```

- `NAME` is the name of the earlier program. Without it, it is `RustDesk`.
- Close ProteoDesk and stop its service first. The command refuses to run beside it.
- With `--replace`, an identity that ProteoDesk already has is moved to a folder `before-takeover-...`. Without it, the command stops.
- On Windows, the installed service has its own settings. Add `--service` in a console of an administrator for them.
- On Linux and macOS, run it as the account that has the settings, for the service as root (`sudo -H`).

The earlier settings stay as they are. Do not run the earlier program with the same ID after this: remove it or give it a new ID.

## Names of the original product

`check_mentions.py` fails on every mention of RustDesk that `mentions.txt` does not allow. The list gives a reason for each group of places. A rule that matches nothing any more has to go. New code uses the names of ProteoDesk; add a rule only for a name that has to stay, such as a third-party library, a signed file or a text that two clients exchange.

`windows-side-by-side-test.ps1` installs a ProteoDesk without a profile beside the stock RustDesk and shows that removing one leaves the other unchanged.

## Packages for Linux, macOS and Android

The workflow `proteodesk-packages.yml` builds a deb, an app and an apk without a profile and checks them on the runner. `check_package.py` compares names, files, scheme and icons with the source:

```sh
python3 tools/proteodesk/check_package.py deb proteodesk-1.5.5.deb   # or: app ProteoDesk.app, apk app-arm64-v8a-release.apk
```

`linux-package-test.sh` installs the deb beside the stock RustDesk, starts both services, upgrades ProteoDesk to a newer version, goes back and removes it again. ID, key and settings have to stay the same. It changes the system, so run it only on a machine that is thrown away. The app has an ad-hoc signature and the apk a debug key: neither is meant for users.

## Logo and icons

`render_brand.py` draws all icons, the banners and the preview picture for GitHub from the three files in `res/brand`. Change one of these files and run it, do not edit the written pictures. The letters of the name are outlines of the font Inter (SIL Open Font License 1.1).
