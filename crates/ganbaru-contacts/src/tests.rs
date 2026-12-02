use crate::{
    CARD_TEXT_PREFIX, CARD_VERSION, CardError, CardMailbox, ContactCard, ENCRYPTION_KEY_BYTES,
    MAILBOX_ID_BYTES, MAX_CARD_BYTES, MAX_DISPLAY_NAME_BYTES, MAX_ENDPOINT_HINT_BYTES,
    MAX_FULL_NAME_BYTES, MAX_RELAY_ADDRESS_BYTES, PersonEncryptionKey, PersonKeyPair,
    PersonPublicKey, RELAY_PIN_BYTES, RelayAddress, RelayHost, SIGNATURE_BYTES, STORED_TIME_FORMAT,
    SignatureError, TrustKind, decode_card, decode_card_text, decode_nonce, encode_card_text,
    encode_nonce, is_stored_timestamp, is_valid_public_key_text, is_valid_request_window,
    nonces_match, request_signature_payload, sign_card, status_signature_payload,
    verification_code, verify,
};
use chrono::{TimeZone, Utc};

#[test]
fn public_key_text_rule_matches_the_parser() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    assert!(is_valid_public_key_text(&key.public_key().to_text()));
    for invalid in [
        "",
        "short",
        &"!".repeat(43),
        &"A".repeat(43),
        &format!("{}B", "A".repeat(42)),
    ] {
        assert!(!is_valid_public_key_text(invalid), "{invalid}");
    }
}

#[test]
fn request_window_stops_at_the_lifetime_and_tolerance() {
    let created = "2026-10-22T10:51:41.000Z";
    for expires in [
        created,
        "2026-10-29T10:51:41.000Z",
        "2026-10-30T10:51:41.000Z",
    ] {
        assert!(is_valid_request_window(created, expires), "{expires}");
    }
    for expires in [
        "2026-10-30T10:51:41.001Z",
        "9999-12-31T23:59:59.000Z",
        "not a timestamp at all",
    ] {
        assert!(!is_valid_request_window(created, expires), "{expires}");
    }
    assert!(!is_valid_request_window("not a timestamp at all", created));
}

#[test]
fn request_window_refuses_text_that_sorts_apart_from_its_time() {
    let far = "9999-01-02T00:00:00.000Z";
    for created in [
        "+9999-01-01T00:00:00.000Z",
        " 9999-01-01T00:00:00.000Z",
        "9999-01-01T00:00:00Z",
    ] {
        assert!(!is_valid_request_window(created, far), "{created}");
    }
}

#[test]
fn stored_timestamp_rule_matches_the_frontend_reader() {
    for readable in [
        "0000-01-01T00:00:00.000Z",
        "2028-02-29T23:59:59.999Z",
        "9999-12-31T23:59:59.999Z",
        format_stored(Utc.with_ymd_and_hms(2026, 10, 22, 10, 51, 41).unwrap()).as_str(),
    ] {
        assert!(is_stored_timestamp(readable), "{readable}");
    }
    for unreadable in [
        "",
        "+10000-01-01T00:00:00.000Z",
        "-0001-01-01T00:00:00.000Z",
        "2026-10-22T10:51:60.000Z",
        "2026-10-22T23:59:60.500Z",
        "2026-02-30T00:00:00.000Z",
        "2026-10-22T24:00:00.000Z",
        "2026-10-22T10:51:41Z",
        "2026-10-22T10:51:41.000000Z",
        "2026-10-22T10:51:41.000+00:00",
        "zzzzzzzzzzzzzzzzzzzzzzzz",
    ] {
        assert!(!is_stored_timestamp(unreadable), "{unreadable}");
    }
}

fn format_stored(time: chrono::DateTime<Utc>) -> String {
    time.format(STORED_TIME_FORMAT).to_string()
}

#[test]
fn request_window_refuses_times_the_frontend_cannot_read() {
    for (created, expires) in [
        ("+10000-01-01T00:00:00.000Z", "9999-12-31T23:59:59.000Z"),
        ("2026-10-22T10:51:60.000Z", "2026-10-29T10:51:41.000Z"),
        ("2026-10-22T10:51:41.000Z", "2026-10-29T10:51:60.000Z"),
    ] {
        assert!(!is_valid_request_window(created, expires), "{created}");
    }
}

#[test]
fn request_window_survives_the_last_representable_date() {
    assert!(!is_valid_request_window(
        "+262142-12-31T23:59:59.000Z",
        "+262142-12-31T23:59:59.000Z",
    ));
}

fn sample_card(key: &PersonKeyPair) -> ContactCard {
    ContactCard {
        public_key: key.public_key(),
        display_name: "Ana".to_string(),
        color: 7,
        full_name: String::new(),
        nonce: [9u8; 16],
        endpoint_hint: "192.168.1.20:43821".to_string(),
        coordinator_fingerprint: Some([3u8; 32]),
        encryption_key: key.encryption_key_pair().public_key(),
        mailbox: None,
        issued_at_ms: 1_760_000_000_000,
    }
}

#[test]
fn key_pair_roundtrips_through_pkcs8_and_signs() {
    let (pkcs8, key) = PersonKeyPair::generate().unwrap();
    let restored = PersonKeyPair::from_pkcs8(&pkcs8).unwrap();
    assert_eq!(key.public_key(), restored.public_key());
    let signature = key.sign(b"payload");
    verify(&restored.public_key(), b"payload", &signature).unwrap();
    assert_eq!(
        verify(&restored.public_key(), b"other", &signature),
        Err(SignatureError::Invalid)
    );
    assert!(PersonKeyPair::from_pkcs8(b"garbage").is_err());
}

#[test]
fn public_key_text_form_and_contact_id_are_stable() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let public_key = key.public_key();
    let text = public_key.to_text();
    assert_eq!(text.len(), 43);
    assert_eq!(PersonPublicKey::from_text(&text).unwrap(), public_key);
    assert!(PersonPublicKey::from_text("short").is_err());
    let id = public_key.contact_id();
    assert!(id.starts_with("person:"));
    assert_eq!(id.len(), "person:".len() + 32);
    assert_eq!(id, public_key.contact_id());
}

#[test]
fn signed_card_roundtrips_through_bytes_and_text() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let card = sample_card(&key);
    let signed = sign_card(&card, &key).unwrap();
    let decoded = decode_card(&signed.bytes).unwrap();
    assert_eq!(decoded, signed);
    let text = signed.text();
    assert!(text.starts_with(CARD_TEXT_PREFIX));
    let from_text = decode_card_text(&format!("  {text}\n")).unwrap();
    assert_eq!(from_text.card, card);
    assert_eq!(from_text.verification_code(), signed.verification_code());
}

#[test]
fn verification_code_follows_the_person_key_across_card_changes() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let card = sample_card(&key);
    let signed = sign_card(&card, &key).unwrap();
    let resigned = sign_card(
        &ContactCard {
            nonce: [7u8; 16],
            endpoint_hint: String::new(),
            coordinator_fingerprint: None,
            issued_at_ms: card.issued_at_ms + 60_000,
            ..card.clone()
        },
        &key,
    )
    .unwrap();
    assert_ne!(resigned.digest, signed.digest);
    assert_eq!(resigned.verification_code(), signed.verification_code());
    assert_eq!(
        signed.verification_code(),
        key.public_key().verification_code()
    );

    let (_, other) = PersonKeyPair::generate().unwrap();
    assert_ne!(
        other.public_key().verification_code(),
        signed.verification_code()
    );
}

#[test]
fn card_without_hint_or_fingerprint_roundtrips() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let card = ContactCard {
        endpoint_hint: String::new(),
        coordinator_fingerprint: None,
        ..sample_card(&key)
    };
    let signed = sign_card(&card, &key).unwrap();
    assert_eq!(decode_card(&signed.bytes).unwrap().card, card);
}

#[test]
fn tampered_card_fails_signature() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let signed = sign_card(&sample_card(&key), &key).unwrap();
    let mut bytes = signed.bytes.clone();
    let name_offset = 4 + 1 + 32 + 1;
    bytes[name_offset] ^= 0x01;
    assert_eq!(decode_card(&bytes), Err(CardError::Signature));
    let mut truncated = signed.bytes.clone();
    truncated.pop();
    assert_eq!(decode_card(&truncated), Err(CardError::Bounds));
    let mut extended = signed.bytes.clone();
    extended.push(0);
    assert_eq!(decode_card(&extended), Err(CardError::Bounds));
}

#[test]
fn card_signed_by_another_key_is_rejected() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let (_, other) = PersonKeyPair::generate().unwrap();
    let card = sample_card(&key);
    assert_eq!(sign_card(&card, &other), Err(CardError::Signature));
}

#[test]
fn card_rejects_unknown_magic_and_bad_text() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let signed = sign_card(&sample_card(&key), &key).unwrap();
    let mut bytes = signed.bytes.clone();
    bytes[0] = b'X';
    assert_eq!(decode_card(&bytes), Err(CardError::Format));
    assert_eq!(decode_card_text("GANB"), Err(CardError::Text));
    assert_eq!(decode_card_text("GANB-***"), Err(CardError::Text));
    assert_eq!(decode_card_text(""), Err(CardError::Text));
}

#[test]
fn oversized_fields_are_rejected_before_signing() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let long_name = ContactCard {
        display_name: "a".repeat(MAX_DISPLAY_NAME_BYTES + 1),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&long_name, &key), Err(CardError::Bounds));
    let long_hint = ContactCard {
        endpoint_hint: "h".repeat(MAX_ENDPOINT_HINT_BYTES + 1),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&long_hint, &key), Err(CardError::Bounds));
    let blank_name = ContactCard {
        display_name: "   ".to_string(),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&blank_name, &key), Err(CardError::Field));
    let bad_color = ContactCard {
        color: 32,
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&bad_color, &key), Err(CardError::Bounds));
    let long_full_name = ContactCard {
        full_name: "f".repeat(MAX_FULL_NAME_BYTES + 1),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&long_full_name, &key), Err(CardError::Bounds));
}

#[test]
fn a_card_carries_an_optional_displayable_full_name() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let plain = sign_card(&sample_card(&key), &key).unwrap();
    assert_eq!(decode_card(&plain.bytes).unwrap().card.full_name, "");

    let named = ContactCard {
        full_name: "Ana María López".to_string(),
        ..sample_card(&key)
    };
    let signed = sign_card(&named, &key).unwrap();
    assert_eq!(decode_card(&signed.bytes).unwrap().card, named);
    assert_eq!(
        signed.bytes.len(),
        plain.bytes.len() + "Ana María López".len()
    );

    for refused in ["   ", "Ana\u{202E}"] {
        let card = ContactCard {
            full_name: refused.to_string(),
            ..sample_card(&key)
        };
        assert_eq!(sign_card(&card, &key), Err(CardError::Field), "{refused:?}");
    }
}

#[test]
fn verification_code_is_crockford_groups_and_stable() {
    let code = verification_code(&[0xffu8; 32]);
    assert_eq!(code, "ZZZZ-ZZZZ-ZZZZ");
    let other = verification_code(&[0u8; 32]);
    assert_eq!(other, "0000-0000-0000");
    let mixed = verification_code(&[0x01u8; 32]);
    assert_eq!(mixed.len(), 14);
    assert!(
        mixed
            .chars()
            .all(|c| c == '-' || "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c))
    );
    assert_eq!(mixed, verification_code(&[0x01u8; 32]));
}

#[test]
fn contact_codes_carry_80_bits_while_live_codes_keep_60() {
    let key = PersonKeyPair::from_seed(&[5u8; 32]).expect("key");
    let contact_code = key.public_key().verification_code();
    let groups: Vec<&str> = contact_code.split('-').collect();

    assert_eq!(groups.len(), 4);
    assert!(groups.iter().all(|group| group.len() == 4));
    assert_eq!(
        contact_code.len() - 3,
        16,
        "16 base32 characters are 80 bits"
    );
    let digest: [u8; 32] =
        <sha2::Sha256 as sha2::Digest>::digest(key.public_key().as_bytes()).into();
    assert!(contact_code.starts_with(&verification_code(&digest)));
    assert_eq!(verification_code(&digest).len(), 14);
}

#[test]
fn request_and_status_payloads_bind_their_inputs() {
    let nonce = [1u8; 16];
    let first = request_signature_payload(&nonce, "request-a");
    let second = request_signature_payload(&[2u8; 16], "request-a");
    let third = request_signature_payload(&nonce, "request-b");
    assert_ne!(first, second);
    assert_ne!(first, third);
    assert_ne!(
        status_signature_payload("request-a", 1),
        status_signature_payload("request-a", 2)
    );
    assert_ne!(first, status_signature_payload("request-a", 0));
}

#[test]
fn nonce_text_roundtrips_and_compares_in_constant_time() {
    let nonce = [5u8; 16];
    let text = encode_nonce(&nonce);
    assert_eq!(text.len(), 22);
    assert_eq!(decode_nonce(&text), Some(nonce));
    assert_eq!(decode_nonce("short"), None);
    assert!(nonces_match(&nonce, &nonce));
    assert!(!nonces_match(&nonce, &[6u8; 16]));
    assert!(!nonces_match(&nonce, &nonce[..8]));
}

#[test]
fn trust_kind_names_expiry_and_activity() {
    for kind in [
        TrustKind::NotAllowed,
        TrustKind::Once,
        TrustKind::SevenDays,
        TrustKind::ThirtyDays,
        TrustKind::UntilRevoked,
    ] {
        assert_eq!(TrustKind::parse(kind.as_str()), Some(kind));
        assert_eq!(
            serde_json::to_value(kind).unwrap(),
            serde_json::Value::String(kind.as_str().to_string())
        );
    }
    assert_eq!(TrustKind::parse("forever"), None);
    let granted = Utc.with_ymd_and_hms(2026, 10, 7, 12, 0, 0).unwrap();
    let week = TrustKind::SevenDays.expires_at(granted).unwrap();
    assert_eq!(week, Utc.with_ymd_and_hms(2026, 10, 14, 12, 0, 0).unwrap());
    assert_eq!(TrustKind::UntilRevoked.expires_at(granted), None);
    assert!(TrustKind::SevenDays.is_active(Some(week), granted));
    assert!(!TrustKind::SevenDays.is_active(Some(week), week));
    assert!(!TrustKind::SevenDays.is_active(None, granted));
    assert!(!TrustKind::NotAllowed.is_active(None, granted));
    assert!(TrustKind::Once.is_active(None, granted));
}

#[test]
fn cards_with_bidi_or_invisible_name_characters_are_refused_even_when_signed() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let spoofed = ContactCard {
        display_name: "Ana\u{202E}".to_string(),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&spoofed, &key), Err(CardError::Field));

    let template = ContactCard {
        display_name: "Anaaaa".to_string(),
        ..sample_card(&key)
    };
    let signed = sign_card(&template, &key).unwrap();
    let name_start = 4 + 1 + 32 + 1;
    for replacement in [
        "Ana\u{202E}",
        "Ana\u{2066}",
        "Ana\u{200B}",
        "Ana\u{FEFF}",
        "Anaa\u{0085}",
    ] {
        let mut bytes = signed.bytes[..signed.bytes.len() - 64].to_vec();
        assert_eq!(replacement.len(), template.display_name.len());
        bytes[name_start..name_start + replacement.len()].copy_from_slice(replacement.as_bytes());
        let signature = key.sign(&bytes);
        bytes.extend_from_slice(&signature);
        assert_eq!(
            decode_card(&bytes),
            Err(CardError::Field),
            "{replacement:?}"
        );
    }

    for name in ["👩\u{200D}💻", "می\u{200C}خواهم"] {
        let card = ContactCard {
            display_name: name.to_string(),
            ..sample_card(&key)
        };
        let signed = sign_card(&card, &key).unwrap();
        assert_eq!(decode_card(&signed.bytes).unwrap().card.display_name, name);
    }
}

/// Every encoding of a point whose order divides 8: the seven y coordinates with either sign bit.
fn small_order_encodings() -> Vec<[u8; 32]> {
    let mut prime = [0xffu8; 32];
    prime[0] = 0xed;
    prime[31] = 0x7f;
    let order_eight = [
        "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
        "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
    ]
    .map(|hex| {
        let mut bytes = [0u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex");
        }
        bytes
    });
    let mut y_values = vec![[0u8; 32], {
        let mut one = [0u8; 32];
        one[0] = 1;
        one
    }];
    y_values.extend(order_eight);
    for low_byte in [0xec, 0xed, 0xee] {
        let mut value = prime;
        value[0] = low_byte;
        y_values.push(value);
    }
    y_values
        .into_iter()
        .flat_map(|y| {
            let mut negative = y;
            negative[31] |= 0x80;
            [y, negative]
        })
        .collect()
}

/// A message among the first 256 for which ring alone accepts the all-identity forgery under `key`.
fn message_ring_alone_accepts(key: &[u8; 32]) -> Option<[u8; 4]> {
    use ring::signature::{ED25519, UnparsedPublicKey};
    let mut forgery = [0u8; 64];
    forgery[0] = 1;
    (0u32..256).map(u32::to_le_bytes).find(|message| {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(message, &forgery)
            .is_ok()
    })
}

#[test]
fn small_order_keys_are_refused_although_ring_accepts_forgeries_under_them() {
    let mut forgery = [0u8; 64];
    forgery[0] = 1;
    for encoding in small_order_encodings() {
        let message = message_ring_alone_accepts(&encoding)
            .unwrap_or_else(|| panic!("{encoding:02x?} should admit a forgery"));
        assert!(crate::is_small_order_public_key(&encoding));
        assert_eq!(
            verify(&PersonPublicKey::from_bytes(encoding), &message, &forgery),
            Err(SignatureError::InvalidKey)
        );
        assert_eq!(
            PersonPublicKey::from_slice(&encoding),
            Err(SignatureError::InvalidKey)
        );
        let text = PersonPublicKey::from_bytes(encoding).to_text();
        assert_eq!(
            PersonPublicKey::from_text(&text),
            Err(SignatureError::InvalidKey)
        );
    }

    let genuine = PersonKeyPair::from_seed(&[4u8; 32]).expect("genuine key");
    let public_key = genuine.public_key();
    assert!(!crate::is_small_order_public_key(public_key.as_bytes()));
    assert_eq!(
        PersonPublicKey::from_text(&public_key.to_text()),
        Ok(public_key)
    );
    assert_eq!(
        verify(&public_key, b"payload", &genuine.sign(b"payload")),
        Ok(())
    );
    assert!(message_ring_alone_accepts(public_key.as_bytes()).is_none());
}

/// Offset of the encryption key in a card with no mailbox: it precedes the mailbox flag, the
/// issue time, and the signature.
fn encryption_key_offset(bytes: &[u8]) -> usize {
    bytes.len() - SIGNATURE_BYTES - 8 - 1 - ENCRYPTION_KEY_BYTES
}

/// Replaces the signature of `body` with one from `key`, so a test can present a field the
/// signer chose rather than one a tamperer broke.
fn resign(mut body: Vec<u8>, key: &PersonKeyPair) -> Vec<u8> {
    body.truncate(body.len() - SIGNATURE_BYTES);
    let signature = key.sign(&body);
    body.extend_from_slice(&signature);
    body
}

fn sample_mailbox() -> CardMailbox {
    CardMailbox {
        relay_address: RelayAddress::parse("relay.example.org:8443").unwrap(),
        relay_pin: [0x5a; RELAY_PIN_BYTES],
        mailbox_id: [0xa5; MAILBOX_ID_BYTES],
    }
}

#[test]
fn encryption_key_is_the_same_on_every_copy_of_the_person_key() {
    let (pkcs8, key) = PersonKeyPair::generate().unwrap();
    let restored = PersonKeyPair::from_pkcs8(&pkcs8).unwrap();
    assert_eq!(
        key.encryption_key_pair().public_key(),
        restored.encryption_key_pair().public_key()
    );
    assert_eq!(
        key.encryption_key_pair().secret_bytes(),
        restored.encryption_key_pair().secret_bytes()
    );
    let seeded = PersonKeyPair::from_seed(&pkcs8[16..48].try_into().unwrap()).unwrap();
    assert_eq!(seeded.public_key(), key.public_key());
    assert_eq!(
        seeded.encryption_key_pair().public_key(),
        key.encryption_key_pair().public_key()
    );
}

#[test]
fn encryption_key_is_domain_separated_from_the_signing_seed() {
    let seed = [7u8; 32];
    let key = PersonKeyPair::from_seed(&seed).unwrap();
    let pair = key.encryption_key_pair();
    assert_ne!(pair.secret_bytes(), &seed);
    assert_ne!(pair.public_key().as_bytes(), key.public_key().as_bytes());
    let other = PersonKeyPair::from_seed(&[8u8; 32]).unwrap();
    assert_ne!(pair.public_key(), other.encryption_key_pair().public_key());
}

#[test]
fn encryption_key_derivation_matches_the_pinned_vector() {
    let key = PersonKeyPair::from_seed(&[7u8; 32]).unwrap();
    let hex = |bytes: &[u8]| -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() };
    assert_eq!(
        hex(key.encryption_key_pair().secret_bytes()),
        "49b6e1adfdcacdd28e6f0cdc78ca68fa9e450233e5594913ff08ff4b3a15f408"
    );
    assert_eq!(
        hex(key.encryption_key_pair().public_key().as_bytes()),
        "587336375192ff15f9cc2392cc186990cc39fd824fbcd5829a68dcf29407dd6c"
    );
}

#[test]
fn pkcs8_with_a_moved_seed_is_refused() {
    let (pkcs8, _) = PersonKeyPair::generate().unwrap();
    let mut shifted = pkcs8.clone();
    shifted[20] ^= 1;
    assert!(PersonKeyPair::from_pkcs8(&shifted).is_err());
    assert!(PersonKeyPair::from_pkcs8(&pkcs8[..40]).is_err());
}

#[test]
fn encryption_public_keys_of_small_order_are_refused() {
    assert!(PersonEncryptionKey::from_bytes([0u8; 32]).is_err());
    let mut one = [0u8; 32];
    one[0] = 1;
    assert!(PersonEncryptionKey::from_bytes(one).is_err());
    assert!(PersonEncryptionKey::from_slice(&[9u8; 31]).is_err());
    assert!(PersonEncryptionKey::from_slice(&[9u8; 33]).is_err());
    let key = PersonKeyPair::from_seed(&[1u8; 32]).unwrap();
    let public = key.encryption_key_pair().public_key();
    assert_eq!(
        PersonEncryptionKey::from_slice(public.as_bytes()),
        Ok(public)
    );
}

#[test]
fn card_carries_the_encryption_key_and_optional_mailbox() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let plain = sign_card(&sample_card(&key), &key).unwrap();
    assert_eq!(plain.bytes[4], CARD_VERSION);
    assert_eq!(
        decode_card_text(&plain.text()).unwrap().card.encryption_key,
        key.encryption_key_pair().public_key()
    );

    let with_mailbox = ContactCard {
        mailbox: Some(sample_mailbox()),
        ..sample_card(&key)
    };
    let signed = sign_card(&with_mailbox, &key).unwrap();
    assert_eq!(decode_card(&signed.bytes).unwrap().card, with_mailbox);
    assert_eq!(signed.bytes.len(), plain.bytes.len() + 1 + 22 + 32 + 16);
}

#[test]
fn the_largest_card_fits_the_card_bound_and_every_text_form_bound() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let largest = ContactCard {
        display_name: "a".repeat(MAX_DISPLAY_NAME_BYTES),
        full_name: "f".repeat(MAX_FULL_NAME_BYTES),
        endpoint_hint: "h".repeat(MAX_ENDPOINT_HINT_BYTES),
        mailbox: Some(CardMailbox {
            relay_address: RelayAddress::parse(&format!(
                "{}:65535",
                "r".repeat(MAX_RELAY_ADDRESS_BYTES - 6)
            ))
            .unwrap(),
            ..sample_mailbox()
        }),
        ..sample_card(&key)
    };
    let signed = sign_card(&largest, &key).unwrap();
    assert_eq!(signed.bytes.len(), 672);
    assert!(signed.bytes.len() <= MAX_CARD_BYTES);
    assert_eq!(decode_card_text(&signed.text()).unwrap().card, largest);
}

#[test]
fn an_earlier_card_version_is_refused_even_when_validly_signed() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let signed = sign_card(&sample_card(&key), &key).unwrap();
    for earlier in 1..CARD_VERSION {
        let mut legacy = signed.bytes.clone();
        legacy[4] = earlier;
        assert_eq!(decode_card(&resign(legacy, &key)), Err(CardError::Format));
    }
    let mut future = signed.bytes.clone();
    future[4] = CARD_VERSION + 1;
    assert_eq!(decode_card(&resign(future, &key)), Err(CardError::Format));
}

#[test]
fn a_card_whose_encryption_key_was_swapped_fails_the_signature() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let (_, other) = PersonKeyPair::generate().unwrap();
    let signed = sign_card(&sample_card(&key), &key).unwrap();
    let offset = encryption_key_offset(&signed.bytes);
    let mut swapped = signed.bytes.clone();
    swapped[offset..offset + ENCRYPTION_KEY_BYTES]
        .copy_from_slice(other.encryption_key_pair().public_key().as_bytes());
    assert_eq!(decode_card(&swapped), Err(CardError::Signature));
    let mut flipped = signed.bytes.clone();
    flipped[offset + 5] ^= 1;
    assert_eq!(decode_card(&flipped), Err(CardError::Signature));
}

#[test]
fn a_card_signed_over_an_unusable_encryption_key_is_refused() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let signed = sign_card(&sample_card(&key), &key).unwrap();
    let offset = encryption_key_offset(&signed.bytes);
    let mut zero = signed.bytes.clone();
    zero[offset..offset + ENCRYPTION_KEY_BYTES].fill(0);
    assert_eq!(decode_card(&resign(zero, &key)), Err(CardError::Field));
}

#[test]
fn signing_refuses_an_encryption_key_the_person_key_does_not_derive() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let (_, other) = PersonKeyPair::generate().unwrap();
    let card = ContactCard {
        encryption_key: other.encryption_key_pair().public_key(),
        ..sample_card(&key)
    };
    assert_eq!(sign_card(&card, &key), Err(CardError::Field));
}

#[test]
fn mailbox_fields_are_bounded_and_the_flag_is_strict() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    assert_eq!(RelayAddress::parse(""), Err(CardError::Bounds));
    assert_eq!(
        RelayAddress::parse(&"r".repeat(MAX_RELAY_ADDRESS_BYTES + 1)),
        Err(CardError::Bounds)
    );
    for address in ["relay example", "relay\u{0}", "rélay.example", "relay\n"] {
        assert_eq!(
            RelayAddress::parse(address),
            Err(CardError::Field),
            "{address:?}"
        );
    }

    let signed = sign_card(&sample_card(&key), &key).unwrap();
    let flag = signed.bytes.len() - SIGNATURE_BYTES - 8 - 1;
    let mut bad_flag = signed.bytes.clone();
    bad_flag[flag] = 2;
    assert_eq!(decode_card(&resign(bad_flag, &key)), Err(CardError::Format));
}

#[test]
fn a_signed_mailbox_with_hostile_lengths_or_trailing_bytes_is_refused() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let card = ContactCard {
        mailbox: Some(sample_mailbox()),
        ..sample_card(&key)
    };
    let signed = sign_card(&card, &key).unwrap();
    let flag = signed.bytes.len() - SIGNATURE_BYTES - 8 - (1 + 1 + 22 + 32 + 16);
    assert_eq!(signed.bytes[flag], 1);

    let mut oversize = signed.bytes.clone();
    oversize[flag + 1] = (MAX_RELAY_ADDRESS_BYTES + 1) as u8;
    assert_eq!(decode_card(&resign(oversize, &key)), Err(CardError::Bounds));

    let mut overrun = signed.bytes.clone();
    overrun[flag + 1] = 64;
    assert!(decode_card(&resign(overrun, &key)).is_err());

    let mut non_ascii = signed.bytes.clone();
    non_ascii[flag + 2] = 0xc3;
    non_ascii[flag + 3] = 0xa9;
    assert_eq!(decode_card(&resign(non_ascii, &key)), Err(CardError::Field));

    let mut truncated = signed.bytes[..flag + 10].to_vec();
    truncated.extend_from_slice(&[0u8; SIGNATURE_BYTES]);
    assert!(decode_card(&truncated).is_err());

    let mut trailing = signed.bytes.clone();
    trailing.push(0);
    assert_eq!(decode_card(&trailing), Err(CardError::Bounds));

    let mut padded = signed.bytes[..signed.bytes.len() - SIGNATURE_BYTES].to_vec();
    padded.push(0);
    let signature = key.sign(&padded);
    padded.extend_from_slice(&signature);
    assert!(decode_card(&padded).is_err());
}

#[test]
fn a_tampered_mailbox_fails_the_signature() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let card = ContactCard {
        mailbox: Some(sample_mailbox()),
        ..sample_card(&key)
    };
    let signed = sign_card(&card, &key).unwrap();
    for from_end in [
        SIGNATURE_BYTES + 8 + 1,
        SIGNATURE_BYTES + 8 + 20,
        SIGNATURE_BYTES + 8 + 60,
    ] {
        let mut tampered = signed.bytes.clone();
        let index = tampered.len() - from_end;
        tampered[index] ^= 1;
        assert_eq!(
            decode_card(&tampered),
            Err(CardError::Signature),
            "{from_end}"
        );
    }
}

/// Encodes a validly signed card whose mailbox carries `address` as raw bytes, bypassing the
/// typed address so a hostile issuer can be simulated.
fn card_with_raw_relay_address(key: &PersonKeyPair, address: &str) -> Vec<u8> {
    let card = ContactCard {
        mailbox: Some(sample_mailbox()),
        ..sample_card(key)
    };
    let signed = sign_card(&card, key).unwrap();
    let old_length = sample_mailbox().relay_address.as_str().len();
    let flag = signed.bytes.len() - SIGNATURE_BYTES - 8 - (1 + 1 + old_length + 32 + 16);
    let tail_start = flag + 2 + old_length;
    let mut bytes = signed.bytes[..flag + 1].to_vec();
    bytes.push(address.len() as u8);
    bytes.extend_from_slice(address.as_bytes());
    bytes.extend_from_slice(&signed.bytes[tail_start..]);
    resign(bytes, key)
}

#[test]
fn a_signed_card_with_an_undialable_relay_address_is_refused() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    let hostile = [
        "https://relay.example.org:443",
        "relay.example.org",
        "relay.example.org:",
        "relay.example.org:0",
        "relay.example.org:65536",
        "relay.example.org:+80",
        "relay.example.org:80/path",
        "user@relay.example.org:80",
        "relay.example.org:80?x",
        "localhost:22",
        "LOCALHOST:22",
        "app.localhost:22",
        "127.0.0.1:631",
        "127.1.2.3:631",
        "0.0.0.0:80",
        "0.1.2.3:80",
        "224.0.0.1:80",
        "169.254.169.254:80",
        "255.255.255.255:80",
        "127.1:80",
        "2130706433:80",
        "[::1]:8080",
        "[::]:80",
        "[ff02::1]:80",
        "[fe80::1]:80",
        "[febf::1]:80",
        "[::ffff:127.0.0.1]:80",
        "[::ffff:169.254.1.1]:80",
        "::1:8080",
        "[::1]",
        "[::1]8080",
        "[2001:db8::1]:80:90",
        "-relay.example.org:80",
        "relay-.example.org:80",
        "relay..example.org:80",
        "relay.example.org.:80",
        "re_lay.example.org:80",
        ":80",
    ];
    for address in hostile {
        assert_eq!(
            RelayAddress::parse(address),
            Err(CardError::Field),
            "{address:?}"
        );
        let bytes = card_with_raw_relay_address(&key, address);
        assert_eq!(decode_card(&bytes), Err(CardError::Field), "{address:?}");
    }
}

#[test]
fn dns_names_and_external_or_private_ip_literals_are_accepted_as_relay_addresses() {
    let (_, key) = PersonKeyPair::generate().unwrap();
    for address in [
        "relay.example.org:8443",
        "Relay-1.Example.org:1",
        "relay:65535",
        "8.8.8.8:443",
        "192.168.1.20:8443",
        "10.0.0.5:8443",
        "172.16.4.2:8443",
        "[2001:db8::1]:8443",
        "[fd00::5]:8443",
        "[2606:4700:4700::1111]:443",
    ] {
        let parsed = RelayAddress::parse(address).unwrap_or_else(|_| panic!("{address:?}"));
        assert_eq!(parsed.as_str(), address);
        let bytes = card_with_raw_relay_address(&key, address);
        let decoded = decode_card(&bytes).unwrap_or_else(|_| panic!("{address:?}"));
        assert_eq!(decoded.card.mailbox.unwrap().relay_address, parsed);
    }
    let name = RelayAddress::parse("relay.example.org:8443").unwrap();
    assert_eq!(
        name.host(),
        &RelayHost::Name("relay.example.org".to_string())
    );
    assert_eq!(name.port(), 8443);
    let v6 = RelayAddress::parse("[2001:db8::1]:443").unwrap();
    assert_eq!(v6.host(), &RelayHost::Ip("2001:db8::1".parse().unwrap()));
    assert_eq!(v6.port(), 443);
}

#[test]
fn encryption_keys_compare_by_the_point_they_decode_to() {
    let scalar = [0x41u8; ENCRYPTION_KEY_BYTES];
    let key = PersonKeyPair::from_seed(&[9u8; 32])
        .unwrap()
        .encryption_key_pair()
        .public_key();
    let mut high_bit = *key.as_bytes();
    high_bit[31] |= 0x80;
    let high_bit = PersonEncryptionKey::from_bytes(high_bit).unwrap();
    assert_ne!(high_bit, key);
    assert!(high_bit.same_point(&key));
    assert_eq!(
        x25519_dalek::x25519(scalar, *high_bit.as_bytes()),
        x25519_dalek::x25519(scalar, *key.as_bytes())
    );

    // The base point u = 9 and its non-canonical encoding u + p, with and without the top bit.
    let mut base = [0u8; ENCRYPTION_KEY_BYTES];
    base[0] = 9;
    let mut above_p = [0xffu8; ENCRYPTION_KEY_BYTES];
    above_p[0] = 0xed + 9;
    above_p[31] = 0x7f;
    let mut above_p_high = above_p;
    above_p_high[31] = 0xff;
    let base = PersonEncryptionKey::from_bytes(base).unwrap();
    for encoding in [above_p, above_p_high] {
        let other = PersonEncryptionKey::from_bytes(encoding).unwrap();
        assert_ne!(other, base);
        assert!(other.same_point(&base), "{other:?}");
        assert_eq!(other.canonical_bytes(), *base.as_bytes());
        assert_eq!(
            x25519_dalek::x25519(scalar, encoding),
            x25519_dalek::x25519(scalar, *base.as_bytes())
        );
    }
    assert!(!base.same_point(&key));
    assert_eq!(key.canonical_bytes(), *key.as_bytes());
}

/// The canonical signed encoding of `card` under `key`. [`sign_card`] also requires the
/// encryption key `key` derives, which a decoder cannot check from the public key alone, so a
/// card naming another encryption key is signed with the derived one and the named key is put
/// back in its place before signing again.
fn canonical_card_bytes(card: &ContactCard, key: &PersonKeyPair) -> Vec<u8> {
    let derived = key.encryption_key_pair().public_key();
    let mut own = card.clone();
    own.encryption_key = derived;
    let mut bytes = sign_card(&own, key).unwrap().bytes;
    if card.encryption_key != derived {
        let start = bytes
            .windows(ENCRYPTION_KEY_BYTES)
            .position(|window| window == derived.as_bytes())
            .unwrap();
        bytes[start..start + ENCRYPTION_KEY_BYTES].copy_from_slice(card.encryption_key.as_bytes());
        bytes = resign(bytes, key);
    }
    bytes
}

/// A xorshift64 step, so mutation runs repeat exactly.
fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn malformed_cards_are_refused_and_accepted_cards_are_canonical() {
    let key = PersonKeyPair::from_seed(&[0x2c; 32]).unwrap();
    let card = ContactCard {
        mailbox: Some(sample_mailbox()),
        ..sample_card(&key)
    };
    let bytes = sign_card(&card, &key).unwrap().bytes;
    assert_eq!(decode_card(&bytes).unwrap().card, card);
    for length in 0..bytes.len() {
        assert!(decode_card(&bytes[..length]).is_err(), "{length}");
        let truncated = encode_card_text(&bytes[..length]);
        assert!(decode_card_text(&truncated).is_err(), "{length}");
    }
    for tail in [&[0u8][..], &[0xff; 9][..]] {
        assert!(decode_card(&[&bytes[..], tail].concat()).is_err());
    }
    assert_eq!(
        decode_card(&vec![0; MAX_CARD_BYTES + 1]).err(),
        Some(CardError::Bounds)
    );
    let mut state = 0xc0ffee;
    for round in 0..2_000 {
        let random = next_random(&mut state);
        let body_end = bytes.len() - SIGNATURE_BYTES;
        let index = (random % body_end as u64) as usize;
        let mut body = bytes[..body_end].to_vec();
        match (random >> 32) % 3 {
            0 => body[index] ^= 1 << ((random >> 40) % 8),
            1 => body.insert(index, (random >> 48) as u8),
            _ => drop(body.remove(index)),
        }
        body.extend_from_slice(&[0; SIGNATURE_BYTES]);
        // Signed again, the mutation reaches the field checks instead of stopping at the
        // signature.
        let resigned = resign(body, &key);
        if let Ok(decoded) = decode_card(&resigned) {
            let reencoded = canonical_card_bytes(&decoded.card, &key);
            assert_eq!(reencoded, resigned, "mutation {round} is not canonical");
        }
        let mut damaged = bytes.clone();
        damaged[index] ^= 1;
        assert!(decode_card(&damaged).is_err(), "unsigned mutation {round}");
    }
}

#[test]
fn malformed_card_text_relay_addresses_and_trust_names_are_refused() {
    let key = PersonKeyPair::from_seed(&[0x2d; 32]).unwrap();
    let text = encode_card_text(&sign_card(&sample_card(&key), &key).unwrap().bytes);
    let encoded = text.strip_prefix(CARD_TEXT_PREFIX).unwrap();
    for hostile in [
        String::new(),
        CARD_TEXT_PREFIX.to_string(),
        encoded.to_string(),
        format!("{text}="),
        format!("{text}A"),
        format!("{text}!"),
        format!("{CARD_TEXT_PREFIX}{}", "A".repeat(1 << 20)),
        format!("{CARD_TEXT_PREFIX}{}", "\u{e9}".repeat(64)),
        text.replace(CARD_TEXT_PREFIX, &CARD_TEXT_PREFIX.to_lowercase()),
    ] {
        assert!(decode_card_text(&hostile).is_err(), "{hostile:.80}");
    }
    let long_name = format!("{}.org:443", "a".repeat(MAX_RELAY_ADDRESS_BYTES));
    let long_label = format!("{}.org:443", "a".repeat(64));
    for hostile in [
        "",
        ":",
        ":443",
        "relay.example.org",
        "relay.example.org:",
        "relay.example.org:0",
        "relay.example.org:65536",
        "relay.example.org:+443",
        "relay.example.org:443:443",
        "[::1]:443",
        "[2001:db8::1]",
        "[2001:db8::1:443",
        "2001:db8::1:443",
        "user@relay.example.org:443",
        "relay.example.org:443/path",
        "relay example.org:443",
        "localhost:443",
        "127.0.0.1:443",
        "0.0.0.0:443",
        "224.0.0.1:443",
        "169.254.1.1:443",
        "r\u{e9}lay.org:443",
        "\u{0}:443",
        &long_name,
        &long_label,
    ] {
        assert!(RelayAddress::parse(hostile).is_err(), "{hostile:.80}");
    }
    for hostile in [
        "",
        "Once",
        "once ",
        "until-revoked",
        "\u{0}",
        "not_allowed\n",
    ] {
        assert_eq!(TrustKind::parse(hostile), None, "{hostile:?}");
    }
}
