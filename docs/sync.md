# Clipboard sync protocol

Devices talk directly over the local network. There is no server.

## Pairing

The PC shows a QR code holding this URI:

    keyboardplus://pair?v=1&id=<pc id, 32 hex>&key=<shared key, 64 hex>&port=<tcp port>&hosts=<ip,ip>&name=<pc name>

The key is 256 random bits. Anyone who has the code can join, so it is only
shown on the PC's screen. "Unlink all devices" replaces it.

## Connection

The phone connects to the PC over TCP (port 47821 unless taken) and keeps the
connection open.

1. Phone sends `CBP1` and a 16-byte random nonce.
2. PC sends a 16-byte random nonce.
3. Both derive one key per direction:
   `HMAC-SHA256(shared key, "c2s" | phone nonce | PC nonce)` and the same with `"s2c"`.
4. Everything after is frames: a 4-byte big-endian length, then AES-256-GCM
   ciphertext and 16-byte tag. The GCM nonce is 4 zero bytes and an 8-byte
   big-endian frame counter starting at 0, per direction.

Fresh nonces give fresh keys, so recorded traffic cannot be replayed.

The first byte of each decrypted frame is its type:

| Type | Payload |
|------|---------|
| 1 hello | device name, UTF-8. First frame from the phone, then from the PC |
| 2 text | UTF-8 with `\n` line endings |
| 3 image | PNG |
| 4 ping | empty. The phone sends one every 45 s and the PC answers |
| 5 entry | one history entry: flags (1 = pinned), type 2 or 3, age (`u64`, ms since it was copied), then the text or PNG |
| 6 ask | empty. Asks the other side to send all its entries |
| 7 deleted | records of 40 bytes: the digest of a deleted entry, then its age (`u64`, ms since it was deleted) |
| 8 pins | records of 41 bytes: an entry's digest, flags (1 = pinned), then the age of that choice (`u64`, ms) |

Types 2 and 3 are something just copied and go on the receiver's clipboard.
Entries do not: they are merged into the history by age. **Sync all entries**
sends every entry, then an ask.

Frames are limited to 12 MB (1 KB before the hello is verified).

## Pinning

Each side remembers when an entry was last pinned or unpinned. It sends a choice
at once, preceded by the entry itself when pinning, and all its choices when a
connection opens. The receiver applies a choice that is newer than its own, so
the latest one wins. A pinned flag in a later entry does not overrule a choice.

## Deleting

A digest is the SHA-256 of an entry's type byte (2 or 3) followed by its content,
that is, of the frame that copying it would send. Each side keeps its last 200
deletions. It sends a new one at once, and all of them when a connection opens,
so that one made out of reach still arrives. The receiver removes a matching
entry, pinned or not, if it was copied before the deletion, and refuses it in
later entries. Copying the same thing again forgets the deletion.

## Finding the PC again

If none of the known addresses answers, the phone broadcasts over UDP, on the
same port number, `CBPD` followed by the first 8 bytes of `SHA-256(shared key)`.
The PC with that key replies with the same bytes.
