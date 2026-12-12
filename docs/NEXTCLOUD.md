# Nextcloud integration

As of 2026-11-11. Direct sync of notebooks with a Nextcloud, without the Nextcloud client. Equivalent to the OneDrive sync: the
same rules for conflicts, trash, folder colors, snippets, finished PDFs and backup.

## Why direct and not via the Nextcloud client

On the PC the previous approach keeps working: storage in a folder that the Nextcloud client synchronizes. The direct sync is
meant for devices that have no reliable two-way folder sync (the new Android app, later iOS), and so that PC and tablet sync
via the **same** storage in the Nextcloud as they do today via OneDrive. It knows Kritzel's rules (conflict copy instead of
overwriting, trash across devices, pause while a notebook is open) that a plain file sync does not know.

**Not both on the same files:** if the sync folder (default `Kritzel/`) additionally lives in a folder that the Nextcloud client
synchronizes, two programs sync the same files. Then exclude the folder in the client ("choose folders") or choose another
folder for the direct sync (field "Ordner in der Nextcloud", folder in the Nextcloud).

## Interfaces (Nextcloud developer manual, Nextcloud 32–36)

| Purpose | Call | Remark |
|---|---|---|
| Start sign-in | `POST /index.php/login/v2` (without authentication) | Response `login` (open in the browser), `poll.endpoint`, `poll.token` |
| Wait for sign-in | `POST <poll.endpoint>` with `token=…` | 404 = not yet, 200 = `server`, `loginName`, `appPassword` (only once). Valid for 20 minutes |
| User ID | `GET /ocs/v2.php/cloud/user?format=json`, header `OCS-APIRequest: true` | `ocs.data.id` can differ from the login name (e-mail) |
| Sign out | `DELETE /ocs/v2.php/core/apppassword` | revokes the app password; locally the user is always signed out |
| Read folder | `PROPFIND` `Depth: 1` on `/remote.php/dav/files/<id>/<path>` | `d:getetag`, `d:getcontentlength`, `d:resourcetype`, `oc:fileid`, `oc:size` |
| Check entry | `PROPFIND` `Depth: 0` | 404 = does not exist |
| Download | `GET` | into `.part`, then renamed |
| Upload | `PUT` with `If-Match: <ETag>` or `If-None-Match: *` | 412 = has changed (like OneDrive), 409 = parent folder missing |
| Large files | Chunked upload v2: `MKCOL /remote.php/dav/uploads/<id>/<name>` + `Destination`, `PUT 00001…`, `MOVE …/.file` | from 20 MB, chunks of 10 MB (Nextcloud: 5 MB to 5 GB) |
| Create folder | `MKCOL` per path segment | 405 = already exists |
| Move | `MOVE` with `Destination: <full address>`, `Overwrite: T` | |
| Delete | `DELETE` | lands in the Nextcloud trash (restorable) |
| Entry by ID | `SEARCH /remote.php/dav/` with `oc:fileid` | only if the path is not already known from a listing |

Response headers on upload: `OC-FileId` (`00000259<instance>` → ID `259`), `OC-ETag`/`ETag`. If they are missing, Kritzel
briefly queries the entry.

## Structure in the code

| Part | File | Contents |
|---|---|---|
| Rules without network | `kritzel-core/src/nextcloud.rs` | Normalize server address, login responses, `PROPFIND` body, read multistatus, error texts, encode paths, folder mapping |
| HTTP calls | `kritzel-desktop/src/nextcloud_host.rs` | Login Flow v2, WebDAV commands, chunked upload, remembered paths per ID |
| Sync | `kritzel-desktop/src/onedrive_host.rs` | Provider-neutral: `Account` (OneDrive or Nextcloud) and `Conn`; the basic commands (`list`, `stat`, `download`, `upload`, `ensure_folder`, `move_item`, `delete_*`) pick the provider |
| Window | `kritzel-desktop/src/onedrive_ui.rs` | "Sicherung und Cloud" (backup and cloud): choose provider, sign in, sync, sign out |

Decisions:

- **ID = `oc:fileid`.** Like the OneDrive ID, it stays the same when moving. The sync uses it to remember finished PDFs
  (`pdf_id`) and snippets. The account remembers paths for IDs from every listing. Only unknown IDs (e.g. after a restart) cost a
  `SEARCH` request. A WebDAV server without `oc:fileid` gets `path:<path>`.
- **State = ETag, not a hash.** Nextcloud only fills `oc:checksums` if a client sends them along. With the ETag as state the sync
  decides cautiously: a different ETag = changed, after which it checks the notebook header (`peek_remote`) before replacing
  anything. In the worst case an unchanged notebook is downloaded once more; nothing is ever overwritten silently.
- **Configurable folder** (default `Kritzel`): all sync paths (`Kritzel/_data/…`, `Kritzel/<subject>/<title>.pdf`,
  `Kritzel/_backup`) are mapped onto this folder (`nextcloud::map_root`).
- **One provider at a time.** Whoever is connected signs out before choosing the other. The sync state files are kept
  separately per provider (`nextcloud_sync_state.json` etc.) so that switching does not mix things up.
- **Sign-in in the browser** (Login Flow v2): works with SSO, two-factor and university accounts; Kritzel never sees the actual
  password. The app password is stored, like the OneDrive sign-in, in a file next to the configuration.
- **One connection for all calls** (shared `ureq::Agent` with keep-alive): noticeably faster than a new one per call.
- **Only valid certificates** (rustls with Web PKI). Self-signed certificates are rejected, with a clear message. `http://`
  works, but the window warns because the app password is then transmitted in clear text.
- **Speed:** everything runs in the sync threads. Within a frame the UI only checks whether a result is in the channel. Like with
  OneDrive, the sync rests while a notebook is open.

## Limits and risks

- **Browser app (WASM):** by default a Nextcloud does not allow calls from foreign web pages (CORS). The direct sync is therefore
  reserved for the desktop and the new Android app (see below: a Nextcloud app solves this).
- **The legacy Android app** does not know Nextcloud. Whoever keeps using it only syncs via OneDrive there.
- Large files with a condition (notebooks over 20 MB): the condition is checked before uploading, not atomically when
  assembling. A simultaneous upload from two devices in those seconds is only caught by the next sync.
- The sync does not take shares into account: the same rules apply in a shared folder, but conflicts with other people appear
  as conflict copies.

## Interplay with the Nextcloud client (storage locations in a synchronized folder)

Today: if a storage location (Kritzel folder or subject storage location) lives in a folder that the Nextcloud client
synchronizes, the client syncs file by file. Kritzel does not notice. That works well on the PC but has limits: the client
creates conflicts as "… (conflicted copy …).kritzel" instead of Kritzel's conflict copy, and the new Android app has no such
client.

The direct sync in the cloud window takes the **currently open storage location** (`Library::data_dir`) and stores it in
`<folder>/_data` by ID, like with OneDrive. So it does not replace the client for a folder structure with readable file names,
but is a second, separate storage in the Nextcloud. Whoever already syncs via the client should not point both at the same
notebooks (the window warns if the storage location lives in a path containing "Nextcloud").

Integration with the desktop client (since 2026-11-12, core `nextcloud_client.rs`, host `nextcloud_client_host.rs`):

1. **Detect the client:** `%APPDATA%\Nextcloud\nextcloud.cfg` (Linux `~/.config/Nextcloud/nextcloud.cfg`, macOS
   `~/Library/Preferences/Nextcloud/`; the Flatpak client keeps it under
   `~/.var/app/com.nextcloud.desktopclient.nextcloud/config/Nextcloud/`, its socket stays in `$XDG_RUNTIME_DIR/Nextcloud`) lists the synchronized folders per account (`Folders`, `Multifolders`,
   `FoldersWithPlaceholders` with `localPath`, `targetPath`, `virtualFilesMode`) and the server (`url`, `dav_user`). "Fächer und
   Ablagen" (subjects and storage locations) shows for every storage location whether and where the client syncs it, and
   whether files on demand are on.
2. **State per notebook:** a dedicated thread connects to the client's socket interface (Windows `\\.\pipe\nextcloud-<USERNAME>`,
   Linux `$XDG_RUNTIME_DIR/Nextcloud/socket`; macOS only has XPC, nothing there), queries every notebook of the storage location
   with `RETRIEVE_FILE_STATUS:<path>` and then takes over the `STATUS:` lines the client sends on its own (after `UPDATE_VIEW` it
   asks again). The card shows a cloud at the bottom right like in the file explorer: synced (green), syncing, excluded, error.
   Only without an own sync (otherwise the OneDrive/Nextcloud state applies). The card menu "In Nextcloud teilen …" (share in
   Nextcloud) opens the client's share window (`SHARE:`). Within a frame only a counter is compared; the table is copied on
   change.
3. **Files on demand:** placeholders (Windows: attribute `RECALL_ON_DATA_ACCESS`/`RECALL_ON_OPEN`/`OFFLINE`; Linux:
   `Name.kritzel.nextcloud` with 1 byte in `suffix` mode; in `xattr` mode the real name with the extended attribute
   `user.nextcloud.hydrate_exec`) are no longer read by the library (that would have downloaded them on the UI thread).
   They appear as a card "Nur in der Nextcloud" (only in Nextcloud) with the title from the file name. Tapping downloads them in
   the background (`MAKE_AVAILABLE_LOCALLY`, under Windows additionally by reading), then the library rescans.
4. **The client's conflict files** (`Name (conflicted copy [user ]2026-11-11 123456).kritzel`, `(case clash from …)`, old
   `_conflict-…`): they have the same notebook ID as the original and appear as a warning sign on its card. The card menu "Als
   Konfliktkopie übernehmen" (take over as conflict copy) turns them into a Kritzel conflict copy (new ID, title "… (Konflikt …)",
   `conflict.of` = original). After that they are resolved like any conflict copy (keep this version, the original or both).
5. **Nextcloud storage location without the client** (core `folder_sync.rs`, host `nextcloud_ablage.rs`): in "Fächer und
   Ablagen", "Nextcloud-Ordner …" browses the folders of the Nextcloud (without sign-in, first into the sign-in window). The
   chosen folder becomes a subject with a local copy under `<program data>/nextcloud-ablagen/<id>/<name>`, with the same
   subfolders and file names as on the PC; the notebooks live in the subfolder as usual (`00_Kritzel`). If the folder already
   exists on this device via the client, the dialog suggests the local folder instead.

   Sync file by file with a three-way comparison (local: size and modification time; Nextcloud: ETag; state file
   `nextcloud-ablagen/<id>.json`): one-sided changes travel; both changed → the Nextcloud version is placed next to it as
   "Name (Konflikt …).ext" (notebooks as a Kritzel conflict copy), then the own one is uploaded; only unchanged files are
   deleted, otherwise the file comes back. What was deleted in the Nextcloud, Kritzel moves locally to `.geloescht/` instead of
   deleting it (removed for good after 30 days, at the end of a sync); what was deleted here lands in the Nextcloud trash. Uploading only with `If-Match`/`If-None-Match`. An unchanged
   folder costs one request (the folder's ETag), unchanged subfolders are not re-read. Runs when opening the storage location,
   with the circle icon and after closing a notebook; rests while a notebook is open and never touches the open file.

   Account: the sign-in can apply only to storage locations (`nextcloud.json` with `dataSync: false`); the Kritzel folder then
   keeps syncing with OneDrive or not at all. "Abmelden" (sign out) in the sync of the Kritzel folder keeps the sign-in for
   storage locations; sign out completely in the Nextcloud tab.

Open: conflicts in subfolders that are a file on one side and a folder on the other are left untouched; the folder list while choosing shows no files; switching the Nextcloud account does not re-map existing
Nextcloud storage locations (they report "different account").

## Later: a dedicated Nextcloud app

Nextcloud apps consist of PHP (server) and Vue/JavaScript (UI) and are distributed signed through the app store. Ideas in order
of usefulness:

1. **Previews in "Files":** an `IProvider` for `.kritzel` reads the preview image from the archive (`ZipArchive`; core
   `archive::NotebookPreview`) so that notebooks appear in the Nextcloud with their first page. Register the file type
   `application/x-kritzel` for this (`mimetypemapping.json` via a repair step of the app).
2. **Viewing in the browser:** a viewer entry (`@nextcloud/viewer`) opens `.kritzel` with Kritzel's egui/WASM app. Because the
   app runs on the same address as the Nextcloud, there is no CORS problem; WebDAV works with the session (`requesttoken`). This
   makes the browser app usable without an own server.
3. **Instant sync:** with the Nextcloud app `notify_push` the server reports changes over a WebSocket connection; Kritzel could
   then start a partial sync instead of waiting.
4. **Direct Editing** (`/ocs/v2.php/apps/files/api/v1/directEditing`): the Nextcloud mobile apps could then open `.kritzel` in
   the Kritzel web editor.
5. Dashboard widget "recently edited notebooks", search (`ISearchProvider`) over titles and typed text.

Small improvements to the sync itself, once needed: read `GET /ocs/v1.php/cloud/capabilities` and from Nextcloud 32 set
`X-NC-WebDAV-Auto-Mkcol: 1` when uploading (saves `MKCOL` requests); `PROPFIND Depth: 0` on `Kritzel/_data` before listing, to
finish a run without changes with one request (the ETag of a folder changes with every content below it).
