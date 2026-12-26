# Tools for ProteoDesk

## Windows client with a profile

A profile gives a Windows client its own name, server, key and settings. It becomes part of the program at build time, so it cannot be changed later without a new build. A build without a profile behaves like the normal client.

A profile is a folder with `profile.json` and, if wanted, `logo.png` and `icon.ico`. An example is in `profiles/test`.

| Field | Needed | Value |
|---|---|---|
| `name` | yes | 3 to 32 letters, digits and dashes. Name of the program, the folder and the service |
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

## Logo and icons

`render_brand.py` draws all icons, the banners and the preview picture for GitHub from the three files in `res/brand`. Change one of these files and run it, do not edit the written pictures. The letters of the name are outlines of the font Inter (SIL Open Font License 1.1).
