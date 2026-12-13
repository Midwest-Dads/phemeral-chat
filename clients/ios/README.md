Future Swift UI and camera adapter via UniFFI. No Xcode target yet.

Identity contract for the future client: keep an optional encrypted installation
username in Settings, not in pairing UI. Supply it (including blank) to UniFFI
for fresh pairings only. Use the resolved peer name or **Peer** for titles;
tapping a title edits the local nickname and clearing restores the original.
Use local conversation IDs, never names, for navigation and storage.
