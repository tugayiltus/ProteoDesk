# ProteoDesk user guide

| | |
|---|---|
| Audience | People who connect to a remote computer |
| Status | Baseline, based on the stock RustDesk 1.5.5 client on Linux arm64 |
| Last verified | 2026-12-26 |

You need the client set up by your administrator, the ID of the other computer and its password.

## Start a session

1. Open the client. The bottom of the window shows `Ready`.
2. Under **Control Remote Desktop**, enter the ID.
3. Select **Connect**.
4. In **Password required**, enter the password and select **OK**.

Expected result: the screen of the other computer opens in a new window.

## End a session

Close the session window.

## Let someone connect to you

Under **Your Desktop** you see your **ID** and **One-time password**. Give them only to a person you trust and expect. Anyone who has both can ask for access to your computer.

## Sign in to your account

You need the user name and password of your ProteoDesk account. If you got an invite code, first open the invite page from your administrator and choose a password.

1. Select the address book tab, then **Login**.
2. Enter your user name and password and select **Login**.

Expected result: **My address book** opens. You stay signed in after a restart of the client. To sign out, open **Settings**, **Account**, select **Logout** and confirm with **OK**.

## Use your address book

Your address book follows your account. Other accounts cannot see it, and the same computer can have a different name in each account.

- Add: select the three dots next to **Tags**, then **Add ID**. Enter the **ID** and an **Alias** and select **OK**.
- Rename: select the three dots on the entry, then **Rename**.
- Delete: select the three dots on the entry, then **Delete**, and confirm.

The server keeps passwords of other computers only if your administrator allows it. Otherwise you enter them when you connect. Everyone who can open an address book can read the passwords saved in it.

## Use a shared address book

1. Open the address book tab and select the name above **Tags**.
2. Choose the shared address book from the list.

A pencil below the tags means that you can change entries. An eye means that you can only read them. Changes reach everyone who uses the address book, after a refresh. If an address book is gone, your administrator stopped sharing it with you.

**Set shared password** works only if your administrator allows saved passwords.

## See the devices shared with you

Select the last tab above the list, the one with a screen and a phone. It shows your own devices and those your administrator shares with your group. Select a device group or a person on the left to see only their devices. After a change by the administrator, select the refresh button.

You still need the password of the other computer to connect, unless it is saved in an address book.

## Problems

| Message | What to do |
|---|---|
| `Wrong password` | Ask for the current password and enter it again. |
| `ID does not exist` | Check every digit of the ID. |
| `Remote desktop is offline` | Ask whether the other computer is on and connected. Try again after a minute. |
| `Key mismatch` | Contact your administrator. |

## Not available yet

File transfer, clipboard, audio and mobile use have no tested instructions here.
