# Multiplayer menu

Use `origins.exe --menu multiplayer` to open Multiplayer directly. Press Esc to return to the main menu.

Launch the game without a map argument or use `--menu`. Choose **Multiplayer** to find a LAN match, set up a private match, or edit your classes. Choose **Zombies** to start solo, host, or join a server. The campaign entry opens the separate Steam installation if available.

| Action | Mouse | Keyboard |
| --- | --- | --- |
| Move through a list | Hover or scroll | Up / Down, Page Up / Page Down |
| Select or confirm | Left click | Enter or Space |
| Adjust a value | Click either arrow | Left / Right |
| Back or cancel | Right click | Esc |
| Clear a slot, field, or binding | | Delete |

Press Enter to save a text field. Press Esc to discard it. During a multiplayer match, Esc opens the match menu and Tab shows the scoreboard by default. **Choose Class** changes your loadout on the next spawn. Press X to switch firing modes or adjust a compatible scope while aiming. Control bindings can be changed in **Options → Key Bindings**.

**Create a Class** has five slots. Select a class to change weapons, attachments, camouflage, perks, equipment and wildcards. Select **Save and equip** to apply the draft, including any new name. Backing out discards it. Camouflage costs no points. Edit **Scorestreaks** separately to choose three distinct rewards.

## Playing together

**Public Match → Find Match** looks for an open LAN server running the selected mode. **Host LAN Match** switches from searching to setting up a public lobby. In **Private Match**, choose **Local** for an offline game, **Direct IP** for an unlisted host, or **LAN** to advertise the lobby. The player limit includes the host and bots. Use **Server Browser → Direct Connect** to join by IP address with an optional port.

## Local data

On Windows, `%LOCALAPPDATA%\Origins\multiplayer.json` stores your display name, classes and their names, selected class, scorestreaks, multiplayer field of view and career record. `%LOCALAPPDATA%\Origins\settings.json` holds shared controls and audio preferences. Lobby passwords are kept in memory and excluded from the profile and menu status. Back up both files with the game closed before transferring profiles.
