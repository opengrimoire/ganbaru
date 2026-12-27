# Sync encryption

Status: Implemented in source. Device encryption keys, key epochs, their envelopes and chain links, the relay record and asset chunk formats, the relay and its client, the relay beside an anchor, and encrypted backups exist. The composition has had no external review, and physical acceptance is pending.

## Primitives

Space encryption uses XChaCha20-Poly1305 from RustCrypto `chacha20poly1305` and RFC 9180 HPKE (DHKEM X25519 with HKDF-SHA256 and ChaCha20-Poly1305) from `hpke`, with `x25519-dalek` for static device encryption keys, because `ring` offers neither XChaCha nor static X25519 secrets. `ring` stays the source of randomness for epoch keys, X25519 secrets, and nonces, and of HKDF for subkeys; only HPKE encapsulation draws from the OS generator that the `hpke` crate's `getrandom` feature provides.

Each crate is pinned exactly with default features off. The chosen `hpke` features exclude ML-KEM, NIST curves, and AES. The review on 2026-10-28 found sources matching upstream commits, no open RustSec advisories, and twelve new lock entries, of which two are RustCrypto duplicates (`cipher`, `inout`). `inout` is held at 0.2.2 because later 0.2 releases only change code behind a feature this tree does not enable.

## Derived space keys

Each installation keeps one 32-byte device root secret per vault in its key store and derives the Ed25519 writer key and admin key of every space from it with HKDF-SHA256: no salt, and an info string made of a label (`ganbaru-sync/device-writer/v1` or `ganbaru-sync/device-admin/v1`), a zero byte, the 16 space ID bytes, and a key index as 8 big-endian bytes. Derived keys are never stored. Reason: a device in several spaces protects one secret instead of a key per space and writer, while the space ID in the derivation gives every space unrelated keys, so nothing ties a device's writer or admin keys together across spaces and a key made for one space never signs for another.

The admin key uses index 0, so it is the same after Reset sync state. A writer key uses a random index chosen when the writer is created and kept in the device-local writer record, not a counter: a lost record or a Reset would restart a counter and derive an earlier writer key again, whose chain the space may already hold.

## Relay formats

A relay record (`GBSR`) carries one stored operation and its writer certificate, sealed under the space key epoch named in its clear header (space, writer, sequence, epoch) with a random nonce; the header is authenticated as associated data after a purpose label, and an opened record whose operation disagrees with its header is refused. A relay asset chunk (`GBSA`) seals one fixed-size chunk of a file under its own subkey with its header (space, asset id, epoch, index, count) as associated data, and the asset id is an HMAC of the plaintext digest under a per-space subkey of epoch 1, so the relay cannot match files across spaces or against known content. A device opens a record or chunk only with an epoch key it opened from its own envelope, so a removed device opens nothing sealed after its removal. The epoch field of the operation header stays zero; the record header carries it.

A relay authorization record (`GBSL`) seals one envelope of the authorization record store under its own subkey, with its header (space, record id, epoch) as associated data. The id is an HMAC of the envelope under a per-space subkey of epoch 1, so the anchor can tell what the relay lacks while the relay cannot match an id to an envelope, and an opened record whose envelope derives another id is refused. The order the relay gives out is a transport cursor with no authority.

A relay proposal record (`GBSP`) seals one signed proposal in the same way under subkeys of its own. It is sealed only at the current epoch while no removal is pending, decided in one read transaction. The anchor drops every proposal it read whatever the answer was, and the proposer settles it from the log alone, depositing it again after a growing wait, so a lost or dropped proposal costs time and never a wrong answer.

The same record may seal a head request, which a joining device signs with its device key, and a relay head record (`GBSH`) seals the answer under a blind id derived from the request. Every member holds the keys that open and seal both, so the answer carries the anchor's own signature over the space, the charter, the authorization and key epochs, the chain position, the joining device, and the nonce that device drew. The nonce is what makes an old answer useless: a time would let anyone replay a head inside its lifetime and would trust two clocks.

Encryption stops at intermediaries: direct links rely on mutual TLS with pinned certificates, because both ends are members that may read the content anyway, and a record is sealed only when a relay will store it. An always-on anchor is a member, so it holds keys and reads the vault.

Key epoch records stay plain signed operations on the relay, because a lagging member needs one to open its envelope before it can open anything sealed under that epoch. The relay can read their recipient key ids, and those ids are stable across epochs, so it can track membership changes as opaque ids. [Network and privacy](../../data/security/network-and-privacy.md#relay-encryption) owns the full list of what a relay observes.

## Relay access

Each epoch has its own relay access key pair, an Ed25519 key seeded from a subkey of the epoch key. A device authenticates by signing the TLS exporter of its session, so the credential proves it opened that epoch and a captured signature replays on no other connection. The relay stores only public keys, so it cannot impersonate a device to another relay or derive the space key. It also cannot check that a registered key is the real next one, so the first registration wins, and the anchor repairs a wrong one with an admin-signed command. No other admin does, because an admin that lags behind a rotation cannot tell a false epoch from the real one and would restore a removed credential.

A credential of an older epoch obtains only the next key epoch record, for a bounded window. Credentials per device are not needed to cut a removed one: only a device the rotation kept opens that record, so the record itself separates kept members from removed ones, and the relay learns no more about devices than the record already shows. The relay keeps a record until the window of the epoch before it ends, and always keeps the current one. A space holds at most 8 MiB of these records.

## Relay beside an anchor

An always-on anchor can also deliver to other people, through a companion relay. A person with a server at home then needs no second one. The anchor holds the vault keys, so the companion must not become a way to them. [Companion process](../../data/security/network-and-privacy.md#companion-process) owns the resulting rules. The choices and their reasons:

- **Two processes from one binary.** The anchor starts its own binary again with an empty environment. The container image holds only that binary, and one install must give both parts.
- **The companion confines itself, before any input and any thread.** The container and the service run both parts as one user, so file permissions separate nothing. Landlock and seccomp apply per thread, so a later start would leave threads outside.
- **The anchor opens the port and hands it over.** The companion can create no socket, so a break-in cannot reach the home network. This also avoids the TCP rules of Landlock, which need Linux 6.7.
- **No confinement, no companion.** Keeping strangers away from the vault is worth more than support for older systems, where a separate relay still works.
- **Two ports instead of one shared front.** With one port, the process that holds the vault keys would read the bytes of strangers. Two ports also let the anchor stay on a VPN while only the companion is public.
- **The anchor supplies the admin keys.** It already holds the verified log. So the app makes no additional request, no setup code exists for a stranger to use, and a removed admin loses the right without a device online. Only public keys cross, from the trusted side to the other.

## Encrypted backups

A backup file (`GBBK`) seals a whole-vault archive in fixed-size chunks under a random file key, each chunk bound to the header digest, its index, and a final-chunk flag, so truncation, reordering, and swapped chunks fail. The file key is sealed separately, so a backup opens with the space key or the recovery kit and a kit holder needs no device. [Sync](../../data/sync/replication.md#bootstrap-assets-backup-and-compaction) owns the behavior.

## Supply-chain risk

`hpke` has a single publisher who also publishes the dalek crates. That risk is contained by the exact pins, RFC 9180 known-answer tests for the chosen suite, an XChaCha20-Poly1305 known-answer test, cargo-audit, and a reviewed source diff plus the two-week release age on every bump of `hpke`, `x25519-dalek`, or `curve25519-dalek`. Device private keys are stored and compared as Ganbaru's own bytes, never as serialized `hpke` keys, because `hpke` 0.15 changes the serialized form of equivalent keys.

`hpke-rs` was considered as a fallback but pulls NIST curves, AES, and the libcrux stack unconditionally.

ChaCha20-Poly1305 is not key-committing. Space keys are random, so this does not matter for sync records; the primitives must not be used with keys derived from low-entropy secrets.
