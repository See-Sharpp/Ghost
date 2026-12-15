use super::*;
use ed25519_dalek::SigningKey;

fn identity(seed: u8) -> Identity {
    Identity {
        identity: SigningKey::from_bytes(&[seed; 32]),
        code: SigningKey::from_bytes(&[seed + 1; 32]),
    }
}
async fn prepared(me: &Identity, peer: &Identity) -> Prepared {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let std::net::SocketAddr::V4(address) = socket.local_addr().unwrap() else {
        unreachable!()
    };
    prepare_socket(socket, address, 0, &[7; 32], me, &peer.identity_public()).unwrap()
}

#[tokio::test]
async fn offer_binds_certificate_endpoint_identity_and_session() {
    let (a, b) = (identity(1), identity(3));
    let offer = prepared(&a, &b).await.offer;
    verify_offer(&offer, &[7; 32], &b.identity_public(), &a.identity_public()).unwrap();
    assert!(verify_offer(&offer, &[8; 32], &b.identity_public(), &a.identity_public()).is_err());
    assert!(verify_offer(&offer, &[7; 32], &a.identity_public(), &b.identity_public()).is_err());
    for field in 0..4 {
        let mut modified = offer.clone();
        match field {
            0 => modified.endpoint.set_port(1),
            1 => modified.certificate[0] ^= 1,
            2 => modified.fingerprint[0] ^= 1,
            _ => modified.attempt += 1,
        }
        assert!(verify_offer(
            &modified,
            &[7; 32],
            &b.identity_public(),
            &a.identity_public()
        )
        .is_err());
    }
}

#[tokio::test]
async fn mutually_pinned_connection_exports_directional_keys() {
    let (a, b) = (identity(1), identity(3));
    let (a, b) = (prepared(&a, &b).await, prepared(&b, &a).await);
    let (a_offer, b_offer) = (a.offer.clone(), b.offer.clone());
    let (a, b) = tokio::join!(
        establish(a, b_offer, [7; 32], true),
        establish(b, a_offer, [7; 32], false)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.send_key, b.receive_key);
    assert_eq!(b.send_key, a.receive_key);
    assert_ne!(a.send_key, a.receive_key);
    assert_eq!(a.tag, b.tag);
    a.connection.close(0u32.into(), b"done");
}

#[tokio::test]
async fn rejects_certificate_substitution_on_either_side() {
    for server in [true, false] {
        let (a, b) = (identity(1), identity(3));
        let (a, b) = (prepared(&a, &b).await, prepared(&b, &a).await);
        let stranger = prepared(&identity(5), &identity(1)).await;
        let (mut a_offer, mut b_offer) = (a.offer.clone(), b.offer.clone());
        if server {
            b_offer.certificate = stranger.offer.certificate;
        } else {
            a_offer.certificate = stranger.offer.certificate;
        }
        let (a, b) = tokio::join!(
            establish(a, b_offer, [7; 32], true),
            establish(b, a_offer, [7; 32], false)
        );
        assert!(a.is_err() && b.is_err());
    }
}
