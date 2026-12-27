# ProteoDesk client deployment guide

| | |
|---|---|
| Audience | Client administrators |
| Status | Built from source. ProteoDesk has no client release yet |
| Tested | Stock RustDesk client 1.5.5 with stock server 1.1.16, Linux arm64. Packages of the ProteoDesk client on Windows Server 2022 |
| Not tested | A session with the packaged Windows client, Windows 10 and 11, macOS, Android, iOS and Linux amd64 |
| Last verified | 2026-12-26 |

This repository starts from the RustDesk client source. Until ProteoDesk has its own release, use the stock RustDesk 1.5.5 client.

## Connect a Linux client to your server

Prerequisites: the client is installed and running, a root shell, the ID server address and the content of `id_ed25519.pub` from the server operator.

1. Set the ID server: `rustdesk --option custom-rendezvous-server <server address>`
2. Set the public key: `rustdesk --option key <public key>`
3. Set the password for access without a person present: `rustdesk --password <strong password>`. Other local users may see it in the process list or the shell history.
4. Read the device ID: `rustdesk --get-id`
5. Check the server setting: `rustdesk --option custom-rendezvous-server` prints the address.

Expected result: the client window shows `Ready`, and another client on the same server can connect to the ID.

The same settings are in the client under **Settings**, **Network**. They are locked until you select **Unlock network settings** and enter a system password. Changing them in that window has not been tested for this guide.

## API server

`rustdesk --option api-server <URL>` sets the server for accounts and address books. Use the address of the ProteoDesk management API from the server operator. The stock open-source RustDesk server has no such API. Restart the client after the change.

Expected result: the address book tab shows **Login**, and a person can sign in with a ProteoDesk account.

Use an `https://` address. With `http://`, passwords cross the network unprotected. The test used `http://` inside an isolated network only. HTTPS with the stock client has not been tested.

A device appears in the account's device list after someone signs in on it. The entry shows what the client reports and is not proof of the device's identity. The first account to sign in with an ID keeps the entry.

## Enroll a machine

A machine can add itself to the device list during setup, without a person signing in and without an administrator password.

Prerequisites: the client is installed and running, the API server is set, a root shell, and an API token that has only the right **Enroll devices**. Administrators create it in the console.

1. Run `rustdesk --deploy --token <token>`.

   Expected result: `Device deployed.` The console shows the machine under **Devices** with **Enrolled** `Yes`. Its owner is the account that created the token, or the earlier owner if the device was known.

2. Revoke the token when all machines are set up.

Other local users may see the token in the process list while the command runs. This is why it must have only the right to enroll and a short life. Do not leave it in an image or in a script on the machine. The machine does not need it again.

Running the command again changes nothing. Each machine needs its own ID and machine ID, so remove both from an image before you copy it. That step has not been tested.

An enrolled entry records the public key that the machine reported. The stock client never proves that it holds this key. The ProteoDesk client does so when it starts, and the machine is then a verified device. If you enroll a machine while its client is running, restart the client.

## Assign a machine

`rustdesk --assign --token <token>` with the options below changes the entry of the machine it runs on. It needs a token with more rights, so prefer the [command line tool](https://github.com/tugayiltus/ProteoDesk-Server/blob/proteodesk/develop/docs/proteodesk/server/README.md#assign-devices-from-a-script) on an administrator's computer.

| Option | Sets |
|---|---|
| `--user_name` | Owner |
| `--device_group_name` | Device group |
| `--address_book_name` | Shared address book that gets an entry |
| `--address_book_tag`, `--address_book_alias`, `--address_book_note` | Details of that entry |

Expected result: `Done!`. The other options of the stock client, such as `--strategy_name`, `--address_book_password`, `--note`, `--device_username` and `--device_name`, are refused and nothing is changed. The stock client returns exit code 0 even when the server refuses, so a script must check for `Done!`.

## What a ProteoDesk client does in addition

This was tested with a client built from this repository on Linux arm64, as a verified device. The stock client does none of this.

| Order from the console | What the client does |
|---|---|
| Strategy | Sets the listed options and reports which ones it refused. A later strategy or its removal is taken over in the same way |
| New ID | Registers the new ID with the ID server, keeps its key, and reports the result. The machine cannot be reached for up to about 40 seconds |
| End a session | Closes that connection and confirms it |

The client asks for these orders itself. The server needs no open port on the machine. It proves its key for each answer that changes something, so another machine cannot answer in its name.

The client also reports the start and end of connections, the start of file transfers and refused access attempts. It does not report the content of files, the screen or typed text. Tell the people who use the machine about these records if the law where you are requires it. An administrator sets how long they are kept, see the [web guide](https://github.com/tugayiltus/ProteoDesk-Server/blob/proteodesk/develop/docs/proteodesk/web/README.md#read-the-logs).

## Build from source

The workflows of this repository are the complete build instructions. They start on a clean computer, install every tool in a pinned version and end with a tested package.

| Package | Job | Computer |
|---|---|---|
| deb | `linux` in `.github/workflows/proteodesk-packages.yml` | Linux x86_64 |
| dmg | `macos` in the same file | macOS on Apple silicon |
| apk | `android` in the same file | Linux x86_64 |
| msi and exe | `package` in `.github/workflows/proteodesk-windows.yml` | Windows x86_64 |

Each package needs the generated files of `proteodesk-bridge.yml` first. In a fork, start the workflow by hand on the Actions page. On your own computer, run the commands of the job in their order:

```sh
git clone --recurse-submodules https://github.com/tugayiltus/ProteoDesk.git
```

The packages have no signature of Apple or Microsoft, so the system shows a warning.

## Check a download

There is no release yet. The [release guide](https://github.com/tugayiltus/ProteoDesk-Server/blob/proteodesk/develop/docs/proteodesk/release/README.md) says how to verify one, how a release is made and what happens when a key is lost or stolen. To compare files with their description only, use `python3 tools/proteodesk/candidate.py check FOLDER`.

## Build and update a Windows client

You can build a Windows client with your own name, server and settings. See [Windows client with a profile](../../../tools/proteodesk/README.md). The build makes an MSI and an exe package. They have no signature, so Windows shows a warning.

A Windows client with a profile asks its management service for updates every 30 minutes, and never RustDesk. It installs a package only when the signatures are valid and the version is newer. It waits while a session is open. Each device follows the update policy of the [console](https://github.com/tugayiltus/ProteoDesk-Server/blob/proteodesk/develop/docs/proteodesk/web/README.md#plan-updates). A client that was built without a root of trust refuses every update.

This was tested with test keys and a stand-in for the management service. No real release or signing key exists yet.

To go back, remove the client and install the older package. The device keeps its ID.

## Problems

| Message | Action |
|---|---|
| `Key mismatch` | Set the public key again. |
| `Remote desktop is offline` | Check that the other device is on and uses the same server. After a server restart, wait and try again. |
| `The API token is wrong, expired or revoked` | Ask the administrator for a new token. |
| `This API token does not have the scope for this action` | The token lacks the right for this command. |
| `is already used by another machine on the server` | Another machine enrolled with this ID or signed in with it first. |
| `ID does not exist` | Check every digit of the ID. |

## Not available yet

There is no ProteoDesk release to download. The stock client checks RustDesk for its own updates.

Signed packages, packages for macOS and Linux, operating system permissions and distribution to many machines have no tested procedure.

To use the client, see the [user guide](../user/README.md).
